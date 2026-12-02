package build.mycelium.datalith;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import dev.gpui.mobile.GpuiInputActivity;

/** Native host for the system folder picker. All document I/O uses the returned grant. */
public final class DatalithActivity extends GpuiInputActivity {
    private static final int PICK_FOLDER = 841;
    private static final int PICK_THEME = 842;
    private static native void themePicked(String json, String error);
    private static native void folderPicked(String uri, String error);

    private static native void openLink(String url);
    /** Tells Rust the font size setting changed: the app reads {@link #preferredTextSize} again. */
    private static native void textSizeChanged();
    /** Tells Rust whether animations are off, as iOS does on its Reduce Motion notification. */
    private static native void motionChanged(boolean reduce);
    /** Gives Rust this Activity: the JNI context GPUI exposes is the Application. */
    private static native void attach(DatalithActivity activity);

    /** The last font scale sent to Rust, so other configuration changes send nothing. */
    private float fontScale;
    /** Follows the animation settings, which change no configuration. */
    private android.database.ContentObserver motion;
    /** GPUI drew its first frame: the splash screen may go. */
    private volatile boolean drawn;

    @Override protected void onCreate(android.os.Bundle state) {
        super.onCreate(state);
        attach(this);
        fontScale = getResources().getConfiguration().fontScale;
        keepSplashUntilDrawn();
        motion = new android.database.ContentObserver(new android.os.Handler(getMainLooper())) {
            @Override public void onChange(boolean self) { motionChanged(reduceMotion()); }
        };
        for (String setting : new String[] {android.provider.Settings.Global.ANIMATOR_DURATION_SCALE,
                android.provider.Settings.Global.TRANSITION_ANIMATION_SCALE}) {
            getContentResolver().registerContentObserver(
                android.provider.Settings.Global.getUriFor(setting), false, motion);
        }
        motionChanged(reduceMotion());
        if (state == null) deliverLink(getIntent());
    }
    @Override protected void onDestroy() {
        getContentResolver().unregisterContentObserver(motion);
        super.onDestroy();
    }
    /**
     * The splash screen stays until GPUI has drawn, in place of the black of a surface not yet
     * drawn: the window holds its own first draw until then, as the splash screen API suggests.
     * After ten seconds it goes in any case.
     */
    private void keepSplashUntilDrawn() {
        android.view.View content = findViewById(android.R.id.content);
        content.getViewTreeObserver().addOnPreDrawListener(new android.view.ViewTreeObserver.OnPreDrawListener() {
            @Override public boolean onPreDraw() {
                if (!drawn) return false;
                content.getViewTreeObserver().removeOnPreDrawListener(this);
                return true;
            }
        });
        content.postDelayed(this::contentDrawn, 10_000);
        // The app is already drawn beneath: it shows at once, without a fade.
        getSplashScreen().setOnExitAnimationListener(android.window.SplashScreenView::remove);
    }
    /** Called by Rust once GPUI has drawn its first frame. */
    public void contentDrawn() {
        drawn = true;
        runOnUiThread(() -> findViewById(android.R.id.content).invalidate());
    }
    /** Remove animations (Accessibility) sets both animation scales to 0. */
    private boolean reduceMotion() {
        android.content.ContentResolver resolver = getContentResolver();
        return android.provider.Settings.Global.getFloat(resolver,
                android.provider.Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f
            || android.provider.Settings.Global.getFloat(resolver,
                android.provider.Settings.Global.TRANSITION_ANIMATION_SCALE, 1f) == 0f;
    }
    /**
     * The manifest lists {@code fontScale} in {@code configChanges}: GPUI cannot build its App
     * twice in one process, so the Activity is never recreated and the running app follows the
     * new font size here, as iOS does on {@code UIContentSizeCategoryDidChangeNotification}.
     */
    @Override public void onConfigurationChanged(android.content.res.Configuration config) {
        super.onConfigurationChanged(config);
        if (config.fontScale == fontScale) return;
        fontScale = config.fontScale;
        textSizeChanged();
    }
    @Override protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        deliverLink(intent);
    }
    private void deliverLink(Intent intent) {
        if (Intent.ACTION_VIEW.equals(intent.getAction()) && intent.getData() != null
                && "datalith".equals(intent.getData().getScheme())) openLink(intent.getDataString());
    }

    /** Body text size for the person's font size setting: 16 sp at the default scale. */
    public float preferredTextSize() {
        return 16f * getResources().getConfiguration().fontScale;
    }

    /** Paints the status and navigation bars with the theme background and picks icons that contrast with it. */
    public void setSystemBars(int background, boolean lightBackground) {
        runOnUiThread(() -> {
            android.view.Window window = getWindow();
            window.setStatusBarColor(background);
            window.setNavigationBarColor(background);
            android.view.WindowInsetsController controller = window.getInsetsController();
            if (controller == null) return;
            int light = android.view.WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                | android.view.WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
            controller.setSystemBarsAppearance(lightBackground ? light : 0, light);
        });
    }

    /** Reports what was done with a sheet: see {@code sheet::Event::parse} in Rust. */
    private static native void sheetEvent(long id, String kind, int index, String text);
    /** The toast's action (Undo) of the toast {@code id} was tapped. */
    private static native void toastAction(long id);

    /** Shows a native sheet described by Rust: see {@link Sheets}. */
    public void presentSheet(String json) { Sheets.present(this, json, DatalithActivity::sheetEvent); }
    public void updateSheet(String json) { Sheets.update(this, json); }
    public void closeSheet() { Sheets.close(this); }
    public void showToast(String json) { Sheets.toast(this, json, DatalithActivity::toastAction); }

    /** 0: a long press recognized; 1: something committed, a move or a drop; 2: a toggle. */
    public void haptic(int kind) {
        int feedback = kind == 0 ? android.view.HapticFeedbackConstants.LONG_PRESS
            : kind == 1 ? android.view.HapticFeedbackConstants.CONFIRM
            : android.view.HapticFeedbackConstants.CLOCK_TICK;
        runOnUiThread(() -> getWindow().getDecorView().performHapticFeedback(feedback));
    }

    public void copyText(String text) {
        runOnUiThread(() -> {
            android.content.ClipboardManager clipboard =
                (android.content.ClipboardManager) getSystemService(CLIPBOARD_SERVICE);
            if (clipboard != null) clipboard.setPrimaryClip(android.content.ClipData.newPlainText("Path", text));
        });
    }

    public void shareDocument(String path, boolean image) throws java.io.IOException {
        java.io.File file = new java.io.File(path);
        String name = file.getName();
        Uri uri = androidx.core.content.FileProvider.getUriForFile(this, getPackageName() + ".share", file);
        Intent send = new Intent(Intent.ACTION_SEND);
        String mime = "text/plain";
        if (image) {
            String extension = name.substring(name.lastIndexOf('.') + 1).toLowerCase(java.util.Locale.ROOT);
            mime = android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension);
            if (mime == null) mime = "image/*";
        } else if (file.length() <= 128 * 1024) {
            // Binder limits the size of intent extras. The stream always carries the complete file.
            send.putExtra(Intent.EXTRA_TEXT, new String(java.nio.file.Files.readAllBytes(file.toPath()), java.nio.charset.StandardCharsets.UTF_8));
        }
        send.setType(mime);
        send.putExtra(Intent.EXTRA_SUBJECT, name);
        send.putExtra(Intent.EXTRA_STREAM, uri);
        send.setClipData(android.content.ClipData.newRawUri(name, uri));
        send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        startActivity(Intent.createChooser(send, null));
    }

    public void chooseVault() {
        runOnUiThread(() -> {
            try {
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE);
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                    | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION | Intent.FLAG_GRANT_PREFIX_URI_PERMISSION);
                startActivityForResult(intent, PICK_FOLDER);
            } catch (RuntimeException error) { folderPicked(null, error.toString()); }
        });
    }

    public void chooseTheme() {
        runOnUiThread(() -> {
            Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType("*/*");
            intent.putExtra(Intent.EXTRA_MIME_TYPES, new String[] {"application/json", "text/json", "text/plain"});
            try { startActivityForResult(intent, PICK_THEME); }
            catch (RuntimeException error) { themePicked(null, error.toString()); }
        });
    }

    private void readTheme(Uri uri) {
        new Thread(() -> {
            try (java.io.InputStream input = getContentResolver().openInputStream(uri)) {
                if (input == null) throw new java.io.IOException("Could not read the file");
                try (java.io.Reader reader = new java.io.InputStreamReader(input, java.nio.charset.StandardCharsets.UTF_8)) {
                    StringBuilder json = new StringBuilder();
                    char[] chunk = new char[8192];
                    for (int n; (n = reader.read(chunk)) != -1;) json.append(chunk, 0, n);
                    themePicked(json.toString(), null);
                }
            } catch (java.io.IOException | RuntimeException error) { themePicked(null, error.toString()); }
        }, "Datalith theme import").start();
    }

    @Override protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request == PICK_THEME) {
            if (result == Activity.RESULT_OK && data != null && data.getData() != null) readTheme(data.getData());
            return;
        }
        if (request != PICK_FOLDER) return;
        if (result != Activity.RESULT_OK || data == null || data.getData() == null) {
            folderPicked(null, null);
            return;
        }
        Uri tree = data.getData();
        try {
            int flags = data.getFlags() & (Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
            if ((flags & Intent.FLAG_GRANT_WRITE_URI_PERMISSION) == 0) throw new SecurityException("Folder is read-only");
            getContentResolver().takePersistableUriPermission(tree, flags);
            folderPicked(tree.toString(), null);
        } catch (RuntimeException error) { folderPicked(null, error.toString()); }
    }

    public void forgetVault(String grant) {
        Uri uri = Uri.parse(grant);
        for (android.content.UriPermission p : getContentResolver().getPersistedUriPermissions()) {
            if (uri.equals(p.getUri())) getContentResolver().releasePersistableUriPermission(uri,
                (p.isReadPermission() ? Intent.FLAG_GRANT_READ_URI_PERMISSION : 0)
                | (p.isWritePermission() ? Intent.FLAG_GRANT_WRITE_URI_PERMISSION : 0));
        }
    }

    public byte[] vaultOperation(String grant, String op, String relative, String destination,
                                byte[] expected, byte[] content) throws Exception {
        return new DocumentTree(getContentResolver(), Uri.parse(grant)).perform(op, relative, destination, expected, content);
    }
}
