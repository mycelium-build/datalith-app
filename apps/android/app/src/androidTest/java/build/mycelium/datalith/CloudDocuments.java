package build.mycelium.datalith;

import android.database.Cursor;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.provider.DocumentsContract;
import android.database.MatrixCursor;
import android.os.Bundle;
import android.os.CancellationSignal;
import android.os.ParcelFileDescriptor;
import android.provider.DocumentsProvider;
import android.provider.DocumentsContract.Document;
import java.io.*;
import java.nio.file.Files;
import java.util.*;

// This provider runs in the test APK's own process, without the app's Kotlin runtime.
public final class CloudDocuments extends DocumentsProvider {
    static final String AUTHORITY = "build.mycelium.datalith.mobile.test.cloud";
    private static final class Item {
        final String name;
        final File file;
        final int flags;
        Item(String name, File file, int flags) {
            this.name = name;
            this.file = file;
            this.flags = flags;
        }
    }

    private final Map<String, Item> files = new LinkedHashMap<>();
    private final Map<String, String> server = new HashMap<>();
    private final List<Item> uploads = new ArrayList<>();
    private Map<String, Item> stale;
    private boolean lag, cut, offline, fixedName;
    private volatile boolean loading, cancelled;
    private final Queue<String> interruptions = new ArrayDeque<>();
    private Item verifying;
    private String creation;
    private int reads, listings;
    private boolean slowReads;
    private File cache;

    @Override public boolean onCreate() {
        cache = new File(getContext().getCacheDir(), "cloud-test");
        return true;
    }

    @Override public Cursor queryRoots(String[] projection) {
        return new MatrixCursor(projection == null ? new String[]{"root_id"} : projection);
    }

    @Override public boolean isChildDocument(String parent, String child) {
        return parent.equals("root");
    }

    private String add(String name, String content, int flags) throws IOException {
        String id = UUID.randomUUID().toString();
        File file = new File(cache, id);
        Files.write(file.toPath(), content.getBytes());
        files.put(id, new Item(name, file, flags));
        server.put(name, content);
        return id;
    }

    private void reset() throws IOException {
        Files.createDirectories(cache.toPath());
        for (File file : Objects.requireNonNull(cache.listFiles())) Files.delete(file.toPath());
        files.clear();
        server.clear();
        uploads.clear();
        interruptions.clear();
        verifying = null;
        stale = null;
        lag = cut = offline = fixedName = false;
        loading = cancelled = false;
        creation = null;
        reads = listings = 0;
        slowReads = false;
        add("Note.md", "First", 0);
    }

    @Override public synchronized Bundle call(String method, String arg, Bundle extras) {
        Bundle result = new Bundle();
        try {
            switch (method) {
                case "reset": reset(); break;
                case "flush":
                    for (Item entry : uploads)
                        server.put(entry.name, new String(Files.readAllBytes(entry.file.toPath())));
                    uploads.clear();
                    server.forEach(result::putString);
                    break;
                case "refuse":
                case "rename":
                case "filled": creation = method; break;
                case "fixed": fixedName = true; break;
                case "loading": loading = true; break;
                case "cancelled": result.putBoolean("closed", cancelled); break;
                case "lag": lag = true; break;
                case "miss":
                case "short": interruptions.add(method); break;
                case "cut": cut = true; break;
                case "online": offline = false; break;
                case "offline": offline = true; break;
                case "outside":
                    for (Item entry : files.values())
                        if (entry.name.equals("Note.md")) Files.write(entry.file.toPath(), "Outside".getBytes());
                    break;
                case "duplicate":
                    add("Double.md", "One", 0);
                    add("Double.md", "Two", 0);
                    break;
                case "partial": add("Partial.md", "Downloading", Document.FLAG_PARTIAL); break;
                case "slash": add("a/b.md", "Invalid name", 0); break;
                case "slowReads":
                    for (int i = 0; i < 80; i++) add("Plant" + i + ".md", "Leaf", 0);
                    slowReads = true;
                    break;
                case "arrive": add("Arrival.md", "New", 0); break;
                case "listings": result.putInt("count", listings); break;
                case "reads": result.putInt("count", reads); break;
                default: return super.call(method, arg, extras);
            }
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
        return result;
    }

    private Item item(String id) throws FileNotFoundException {
        if (offline) throw new FileNotFoundException("Offline");
        if (id.equals("root")) return new Item("Cloud", cache, 0);
        Item entry = files.get(id);
        if (entry == null) throw new FileNotFoundException(id);
        return entry;
    }

    private Cursor rows(String[] projection, Map<String, Item> docs) {
        String[] columns = projection == null
            ? new String[]{Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME} : projection;
        MatrixCursor cursor = new MatrixCursor(columns);
        docs.forEach((id, file) -> {
            MatrixCursor.RowBuilder row = cursor.newRow();
            for (String column : columns) {
                switch (column) {
                    case Document.COLUMN_DOCUMENT_ID: row.add(id); break;
                    case Document.COLUMN_DISPLAY_NAME: row.add(file.name); break;
                    case Document.COLUMN_MIME_TYPE: row.add(id.equals("root") ? Document.MIME_TYPE_DIR : "text/markdown"); break;
                    case Document.COLUMN_FLAGS: row.add(file.flags | Document.FLAG_SUPPORTS_WRITE |
                        (fixedName ? 0 : Document.FLAG_SUPPORTS_RENAME) | Document.FLAG_SUPPORTS_DELETE); break;
                    case Document.COLUMN_SIZE: row.add(file.file.length()); break;
                    case Document.COLUMN_LAST_MODIFIED: row.add(file.file.lastModified()); break;
                    default: row.add(null);
                }
            }
        });
        return cursor;
    }

    @Override public synchronized Cursor queryDocument(String id, String[] projection) throws FileNotFoundException {
        return rows(projection, Collections.singletonMap(id, item(id)));
    }

    @Override public synchronized Cursor queryChildDocuments(String parent, String[] projection, String sort) throws FileNotFoundException {
        item(parent);
        listings++;
        if (loading) return loadingCursor(projection);
        Map<String, Item> listing = stale == null ? files : stale;
        stale = null;
        return rows(projection, listing);
    }

    private Cursor loadingCursor(String[] projection) {
        Uri tree = DocumentsContract.buildTreeDocumentUri(AUTHORITY, "root");
        Uri uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, "root");
        MatrixCursor cursor = new MatrixCursor(projection) {
            @Override public void close() {
                if (loading) cancelled = true;
                super.close();
            }
        };
        Bundle extras = new Bundle();
        extras.putBoolean(DocumentsContract.EXTRA_LOADING, true);
        cursor.setExtras(extras);
        cursor.setNotificationUri(getContext().getContentResolver(), uri);
        new Handler(Looper.getMainLooper()).postDelayed(() -> {
            if (!cursor.isClosed()) {
                loading = false;
                getContext().getContentResolver().notifyChange(uri, null);
            }
        }, 300);
        return cursor;
    }

    @Override public synchronized String createDocument(String parent, String mime, String name) {
        try {
            String mode = creation;
            creation = null;
            if ("refuse".equals(mode)) return null;
            if (mode == null) return add(name, "", 0);
            add(name, "Existing", 0);
            return add("Adjusted.md", mode.equals("filled") ? "Other" : "", 0);
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
    }

    @Override public synchronized String renameDocument(String id, String name) throws FileNotFoundException {
        Item entry = item(id);
        if (fixedName) throw new UnsupportedOperationException();
        if (lag) stale = new LinkedHashMap<>(files);
        files.remove(id);
        String next = UUID.randomUUID().toString();
        files.put(next, new Item(name, entry.file, entry.flags));
        server.put(name, server.remove(entry.name));
        return next;
    }

    @Override public synchronized void deleteDocument(String id) throws FileNotFoundException {
        server.remove(item(id).name);
        files.remove(id);
    }

    @Override public synchronized ParcelFileDescriptor openDocument(String id, String mode, CancellationSignal signal)
        throws FileNotFoundException {
        Item entry = item(id);
        if (mode.contains("w")) {
            // Upload to the name used when writing, even if a subsequent rename has completed.
            uploads.add(entry);
            verifying = entry;
        } else {
            if (slowReads) android.os.SystemClock.sleep(25);
            reads++;
            if (verifying == entry) {
                verifying = null;
                String interruption = interruptions.poll();
                if ("miss".equals(interruption)) throw new FileNotFoundException("Read-back failed");
                if (cut || "short".equals(interruption)) interruptWrite(entry);
            }
        }
        return ParcelFileDescriptor.open(entry.file, ParcelFileDescriptor.parseMode(mode));
    }

    private void interruptWrite(Item entry) throws FileNotFoundException {
        try (RandomAccessFile file = new RandomAccessFile(entry.file, "rw")) {
            file.setLength(3);
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
        offline = cut;
        cut = false;
        throw new FileNotFoundException("Disconnected after three bytes");
    }
}
