@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
package build.mycelium.datalith

import androidx.core.content.edit
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.core.net.toUri
import android.provider.DocumentsContract
import androidx.activity.compose.BackHandler
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import org.json.JSONArray
import org.json.JSONObject

data class Recent(val uri: Uri, val name: String) {
    val location: String get() {
        val path = DocumentsContract.getTreeDocumentId(uri).substringAfter(':')
        return path.substringBeforeLast('/', "On this device")
    }
}

fun Context.vaultState(uri: Uri) = getSharedPreferences("vault-" + java.util.UUID.nameUUIDFromBytes(uri.toString().toByteArray()), Context.MODE_PRIVATE)

class RecentFolders(private val context: Context) {
    private val prefs = context.getSharedPreferences("folder", 0)
    private val resolver = context.contentResolver
    var last: Uri?
        get() = prefs.getString("tree", null)?.toUri()
        set(value) { prefs.edit { putString("tree", value?.toString()) } }
    var lastShare: Pair<Uri, String>?
        get() = prefs.getString("shareTree", null)?.let { it.toUri() to prefs.getString("shareFolder", "").orEmpty() }
        set(value) {
            prefs.edit {
                putString("shareTree", value?.first?.toString())
                putString("shareFolder", value?.second)
            }
        }
    var all by mutableStateOf(read())
        private set

    private fun read(): List<Recent> {
        val items = JSONArray(prefs.getString("recents", "[]"))
        return List(items.length()) { index ->
            val item = items.getJSONObject(index)
            Recent(item.getString("uri").toUri(), item.getString("name"))
        }
    }

    private fun store(items: List<Recent>) {
        val array = JSONArray()
        items.forEach { array.put(JSONObject().put("uri", it.uri.toString()).put("name", it.name)) }
        prefs.edit { putString("recents", array.toString()) }
        all = items
    }

    fun grant(uri: Uri) {
        val read = Intent.FLAG_GRANT_READ_URI_PERMISSION
        try {
            resolver.takePersistableUriPermission(uri, read or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
        } catch (_: SecurityException) {
            resolver.takePersistableUriPermission(uri, read)
        }
    }

    fun remember(uri: Uri, name: String) {
        store(listOf(Recent(uri, name)) + read().filterNot { it.uri == uri })
    }

    fun forget(uri: Uri) {
        context.vaultState(uri).edit { clear() }
        store(read().filterNot { it.uri == uri })
        if (last == uri) last = null
        if (lastShare?.first == uri) lastShare = null
        resolver.persistedUriPermissions.firstOrNull { it.uri == uri }?.let {
            val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or
                (if (it.isWritePermission) Intent.FLAG_GRANT_WRITE_URI_PERMISSION else 0)
            runCatching { resolver.releasePersistableUriPermission(uri, flags) }
        }
    }
}

@Composable
fun Home(picker: FolderPicker, choose: () -> Unit) {
    Column(Modifier.fillMaxSize().listInsets(),
        horizontalAlignment = Alignment.CenterHorizontally) {
        Spacer(Modifier.height(Tokens.fib21))
        Brand()
        Text("Datalith", Modifier.padding(vertical = Tokens.fib13), style = styles.brandHero)
        RecentList(picker) {
            OpenFolderButton(choose)
            TextButton({ picker.open(null) }, Modifier.fillMaxWidth().heightIn(min = Tokens.barAndroid),
                colors = ButtonDefaults.textButtonColors(containerColor = colors.surface)) {
                PixelIcon("book", tint = colors.text)
                Spacer(Modifier.width(Tokens.fib8))
                Text("Open Documentation", color = colors.text)
            }
        }
    }
}

@Composable
fun Brand(
    modifier: Modifier = Modifier,
    inks: Map<Char, Color> = mapOf('M' to colors.accent, '1' to Color(0xff83b5e1),
        '2' to Color(0xffd5e0ed), '0' to Color.White, 'I' to Color.White),
) {
    val context = LocalContext.current
    val rows = remember { context.assets.open("logo/datalith.txt").bufferedReader().use { it.readLines() } }
    Canvas(modifier.size(96.dp)) {
        val step = size.width / rows.size
        rows.forEachIndexed { y, row ->
            row.forEachIndexed { x, pixel ->
                inks[pixel]?.let { drawRect(it, Offset(x * step, y * step), Size(step, step)) }
            }
        }
    }
}

@Composable
private fun OpenFolderButton(choose: () -> Unit) {
    Button(choose, Modifier.fillMaxWidth().heightIn(min = Tokens.barAndroid)) {
        PixelIcon("folder")
        Spacer(Modifier.width(Tokens.fib8))
        Text("Open a Folder")
    }
}

@Composable
fun VaultSwitcher(picker: FolderPicker, choose: () -> Unit) {
    val close = { picker.switcher = false }
    ModalBottomSheet(close, sheetState = expandedSheet(), containerColor = colors.surface) {
        Column(Modifier.fillMaxSize()) {
            Row(Modifier.padding(horizontal = Tokens.marginAndroid), verticalAlignment = Alignment.CenterVertically) {
                IconButton(close) { PixelIcon("close", "Close") }
                Text("Vaults", Modifier.weight(1f), style = styles.uiSection)
                TextButton(picker::home, contentPadding = PaddingValues(start = Tokens.fib13)) { Text("Home", color = colors.text) }
            }
            Row(Modifier.fillMaxWidth().clickable { picker.open(null) }.heightIn(min = Tokens.rowRecent).padding(horizontal = Tokens.marginAndroid),
                verticalAlignment = Alignment.CenterVertically) {
                PixelIcon("book", large = true)
                Text("Documentation", Modifier.weight(1f).padding(start = Tokens.fib13), style = styles.uiStrong)
                if (picker.folder?.documentation == true) SelectionMark("Current", colors.surface)
            }
            RecentList(picker) {
                OpenFolderButton(choose)
                Spacer(Modifier.height(Tokens.marginAndroid))
            }
        }
    }
}

@Composable
private fun ColumnScope.RecentList(picker: FolderPicker, controls: @Composable ColumnScope.() -> Unit) {
    val all = picker.recents.all
    picker.removal?.let { uri ->
        Text("Removed from the list. No files were deleted.", Modifier.padding(horizontal = Tokens.marginAndroid, vertical = Tokens.fib13),
            color = colors.text, style = styles.uiSecondary)
        LaunchedEffect(uri) {
            kotlinx.coroutines.delay(5000)
            picker.removal = null
        }
    }
    ListWithControls(Modifier.weight(1f).fillMaxWidth(), controls = {
        Column(Modifier.padding(horizontal = Tokens.marginAndroid), content = controls)
    }) { bottom ->
        val end = Tokens.marginAndroid - (Tokens.rowAndroid - Tokens.iconSm * 5 / 7) / 2
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = bottom)) {
            if (all.isNotEmpty()) item { Text("Recents", Modifier.padding(horizontal = Tokens.marginAndroid, vertical = Tokens.fib8), style = styles.uiSection) }
            items(all, key = { it.uri.toString() }) { item ->
                Row(Modifier.fillMaxWidth().heightIn(min = Tokens.rowRecent).clickable { picker.open(item.uri) }
                    .padding(start = Tokens.marginAndroid, end = end),
                    verticalAlignment = Alignment.CenterVertically) {
                    PixelIcon("folder", large = true)
                    Column(Modifier.weight(1f).padding(horizontal = Tokens.fib13)) {
                        Text(item.name, style = styles.uiStrong, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(item.location, color = colors.textMuted, maxLines = 1, style = styles.uiSecondary)
                    }
                    if (item.uri == picker.selected) SelectionMark("Current", colors.surface)
                    IconButton({ picker.remove(item.uri) }) { PixelIcon("close", "Remove " + item.name, small = true) }
                }
                HorizontalDivider(Modifier.padding(horizontal = Tokens.marginAndroid), color = colors.hairline)
            }
        }
    }
}

@Composable
fun OpeningFolder(picker: FolderPicker, choose: () -> Unit) {
    BackHandler { picker.cancelOpening() }
    val uri = picker.selected
    val name = picker.recents.all.firstOrNull { it.uri == uri }?.name
    Column(Modifier.fillMaxSize().safeDrawingPadding().padding(Tokens.marginAndroid),
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
        Text(name ?: "Datalith", style = styles.noteTitle)
        if (picker.loading) {
            LinearProgressIndicator(Modifier.fillMaxWidth().padding(vertical = Tokens.fib21))
            TextButton(picker::cancelOpening) { Text("Cancel") }
        } else {
            Text(picker.failure.orEmpty(), Modifier.padding(vertical = Tokens.fib13))
            if (uri != null) {
                if (picker.canRetry) {
                    Button({ picker.open(uri) }) { Text("Try Again") }
                    TextButton(choose) { Text("Find the folder") }
                } else Button(choose) { Text("Find the folder") }
                TextButton({ picker.remove(uri) }) { Text("Remove from Recents") }
            }
            TextButton(picker::home) { Text("Home", color = colors.text) }
        }
    }
}
