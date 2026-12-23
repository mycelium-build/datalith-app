package build.mycelium.datalith

import android.content.Intent
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.input.TextFieldState
import build.mycelium.datalith.core.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

@Composable
fun Document(vault: Vault) {
    val file = vault.current
    val isList = file?.icon == "todo"
    val state = rememberLazyListState()
    val behavior = FloatingToolbarDefaults.exitAlwaysScrollBehavior(FloatingToolbarExitDirection.Bottom)
    val options = remember { TaskOptions() }
    val fonts = LocalFonts.current
    val reading = remember(vault.source) { if (file?.icon == "note") readNote(vault.source) else null }
    val context = LocalContext.current
    var reveal by remember { mutableStateOf(false) }
    var draft by remember { mutableStateOf(TextFieldState()) }
    val scope = rememberCoroutineScope()
    val list = if (isList) options.list(vault.source) else null
    val cancelEdit = confirmDiscard({ draft.text.toString() != vault.source }) { vault.editing = false }
    BackHandler(enabled = vault.editing) { if (!vault.busy) cancelEdit() }
    BackHandler(enabled = !vault.showFiles && !vault.adding && !vault.searching && options.search) {
        options.search = false
        options.query = ""
    }
    LaunchedEffect(reveal, list?.rows?.size) {
        if (reveal && list != null) {
            state.scrollToItem(list.rows.size + 1)
            reveal = false
        }
    }
    if (vault.searching) {
        Search(vault) { vault.searching = false }
        return
    }
    val scroll = if (isList || vault.editing) null else behavior
    val margin = Tokens.space4 + Tokens.space1
    val inset = Tokens.space12 * 2
    Box(Modifier.fillMaxSize().safeDrawingPadding().imePadding()
        .then(if (scroll != null) Modifier.nestedScroll(scroll) else Modifier)) {
        if (vault.editing) {
            val focus = remember { FocusRequester() }
            BasicTextField(draft, Modifier.fillMaxSize().padding(horizontal = margin)
                .padding(bottom = inset).focusRequester(focus),
                readOnly = vault.busy, textStyle = fonts.body(role = TextKey.CODE).copy(color = rgba(colors().text)))
            LaunchedEffect(Unit) { focus.requestFocus() }
        } else {
            LazyColumn(Modifier.fillMaxSize(), state = state, contentPadding = PaddingValues(top = Tokens.space6, bottom = inset)) {
                item {
                    Title(file?.title ?: text(TextKey.CHOOSE),
                        Modifier.padding(horizontal = margin, vertical = Tokens.space2).semantics {
                            customActions = listOf(CustomAccessibilityAction("Open drawer") {
                                vault.showFiles = true
                                true
                            })
                        },
                        serif = file != null && fonts.serifTitle)
                }
                when {
                    list != null -> checklist(vault, options, list)
                    reading != null -> note(vault, reading)
                    file != null -> item { Text(vault.source, Modifier.padding(margin), style = fonts.body(role = TextKey.CODE)) }
                }
            }
        }
        val bottom = Modifier.align(Alignment.BottomCenter)
        if (vault.adding) {
            TaskInput(bottom, close = { vault.adding = false }) { value, clear ->
                vault.save(addTask(vault.source, value)) {
                    clear()
                    options.reset()
                    reveal = true
                }
            }
        } else {
            val actions: @Composable RowScope.() -> Unit = {
                if (vault.editing) {
                    Tool(TextKey.CANCEL, "close", !vault.busy, cancelEdit)
                    Spacer(Modifier.width(Tokens.rowAndroid * 3))
                } else {
                    Tool(TextKey.BACK, "arrow-left", vault.hasHistory, vault::previous)
                    Tool(TextKey.FORWARD, "arrow-right", vault.forward.isNotEmpty(), vault::next)
                    Tool(TextKey.SEARCH, "search") { vault.searching = true }
                    if (isList) {
                        TaskMenus(options) { scope.launch { state.scrollToItem(0) } }
                    } else if (file != null) {
                        Tool(TextKey.SHARE, "download") {
                            val share = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, vault.source)
                            context.startActivity(Intent.createChooser(share, text(TextKey.SHARE)))
                        }
                    }
                }
            }
            val padding = PaddingValues(horizontal = Tokens.space2)
            if (vault.readOnly || file == null) {
                HorizontalFloatingToolbar(true, modifier = bottom.padding(bottom = Tokens.space4),
                    contentPadding = padding, scrollBehavior = scroll, content = actions)
            } else {
                val primary = when {
                    isList -> TextKey.ADD
                    vault.editing -> TextKey.SAVE
                    else -> TextKey.EDIT
                }
                HorizontalFloatingToolbar(true, modifier = bottom, contentPadding = padding,
                    scrollBehavior = scroll, content = actions, floatingActionButton = {
                        FloatingActionButton(modifier = Modifier.named(primary),
                            containerColor = rgba(if (vault.editing) colors().surfaceSunken else colors().accent),
                            contentColor = rgba(if (vault.editing) colors().text else colors().textOnAccent),
                            onClick = {
                                when {
                                    isList -> vault.adding = true
                                    vault.editing -> vault.save(draft.text.toString())
                                    else -> {
                                        val headers = if (reading?.properties.isNullOrEmpty()) 1 else 2
                                        val index = state.firstVisibleItemIndex - headers
                                        val run = reading?.paragraphs?.getOrNull(index)?.runs?.firstOrNull()
                                        val anchor = run?.let { vault.source.indexOf(it.value) } ?: 0
                                        draft = TextFieldState(vault.source, TextRange(anchor.coerceAtLeast(0)))
                                        vault.editing = true
                                    }
                                }
                            }) { Pixel(if (isList) "plus" else if (vault.editing) "check" else "pen") }
                    })
            }
        }
    }
}

@Composable
fun Tool(key: TextKey, icon: String, enabled: Boolean = true, action: () -> Unit) {
    IconButton(action, Modifier.named(key).size(Tokens.rowAndroid), enabled = enabled) {
        Box(if (key == TextKey.SHARE) Modifier.rotate(180f) else Modifier) { Pixel(icon) }
    }
}

@Composable
private fun Search(vault: Vault, close: () -> Unit) {
    var query by remember { mutableStateOf("") }
    var results by remember(query, vault.indexState) { mutableStateOf(emptyList<RankedHit>()) }
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    BackHandler(onBack = close)
    LaunchedEffect(Unit) {
        focus.requestFocus()
        keyboard?.show()
    }
    LaunchedEffect(query, vault.indexState) {
        val term = query
        if (term.isBlank()) return@LaunchedEffect
        if (vault.indexState == IndexState.ERROR) vault.error = text(TextKey.UNAVAILABLE)
        if (vault.indexState != IndexState.READY) return@LaunchedEffect
        try {
            val hits = vault.search(term)
            if (query == term && vault.indexState == IndexState.READY) results = hits
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            vault.error = e.localizedMessage ?: text(TextKey.UNAVAILABLE)
            close()
        }
    }
    Column(Modifier.fillMaxSize().systemBarsPadding().displayCutoutPadding().imePadding()) {
        Row(Modifier.padding(Tokens.space3), verticalAlignment = Alignment.CenterVertically) {
            OutlinedTextField(query, { query = it }, Modifier.weight(1f).focusRequester(focus),
                singleLine = true, shape = RectangleShape, placeholder = { Text(text(TextKey.SEARCH)) })
            Tool(TextKey.CLOSE, "close", action = close)
        }
        LazyColumn(Modifier.weight(1f), state = key(query) { rememberLazyListState() }) {
            items(results, key = { it.item.path }) { result ->
                SearchResult(result) {
                    vault.select(result.item)
                    close()
                }
            }
        }
    }
}

@Composable
private fun SearchResult(hit: RankedHit, open: () -> Unit) {
    val snippet = remember(hit) {
        buildAnnotatedString {
            append(hit.snippet)
            hit.highlights.forEach {
                addStyle(SpanStyle(fontWeight = FontWeight.Bold), it.start.toInt(), it.end.toInt())
            }
        }
    }
    ListItem(onClick = open, leadingContent = { Pixel(hit.item.icon) },
        trailingContent = {
            Surface(shape = CircleShape, color = rgba(colors().surfaceSunken)) {
                Text(java.text.NumberFormat.getNumberInstance().apply { maximumFractionDigits = 2 }.format(hit.score), Modifier.padding(horizontal = Tokens.space2),
                    style = MaterialTheme.typography.labelSmall)
            }
        },
        supportingContent = { Text(snippet, maxLines = 3) }
    ) {
        Text(hit.item.path, style = LocalFonts.current.body())
    }
}
