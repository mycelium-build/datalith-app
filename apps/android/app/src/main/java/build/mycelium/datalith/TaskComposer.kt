@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
package build.mycelium.datalith

import androidx.core.content.edit
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*
import androidx.compose.ui.focus.*
import java.time.LocalDate
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.TextRange
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.animation.core.*
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.*
import androidx.compose.ui.platform.*
import kotlin.math.roundToInt
import kotlinx.coroutines.flow.first

private enum class Option(val label: String, val prefix: String = "") {
    Priority("Priority"), Date("Due Date"), Project("Project", "+"), Context("Context", "@")
}

private fun String.slug() = trim().trimStart('+', '@').replace(Regex("\\s+"), "-")

class NewTaskDraft(private val prefs: android.content.SharedPreferences, private val key: String) {
    private var field by mutableStateOf(TextFieldValue())
    private val values = mutableStateMapOf<Option, String>()
    private var saving by mutableStateOf(false)
    private var active by mutableStateOf<Option?>(null)
    private var query by mutableStateOf("")

    init {
        prefs.getString(key, null)?.let { raw ->
            val saved = org.json.JSONObject(raw)
            val text = saved.optString("text")
            field = TextFieldValue(text, TextRange(text.length))
            Option.entries.forEach { if (saved.has(it.name)) values[it] = saved.getString(it.name) }
        }
    }

    private fun persist() {
        val draft = org.json.JSONObject().put("text", field.text)
        values.forEach { (option, value) -> draft.put(option.name, value) }
        val saved = draft.toString().takeIf { field.text.isNotEmpty() || values.isNotEmpty() }
        prefs.edit { putString(key, saved) }
    }

    private fun input(): String {
        val text = field.text.trim()
        val words = text.split(Regex("\\s+"))
        return buildList {
            val priority = values[Option.Priority].orEmpty()
            val typedPriority = Regex("^\\([A-Z]\\) ").find(text)?.value
            if (typedPriority != null) add(typedPriority.trim())
            else if (priority.isNotEmpty()) add("($priority)")
            add(LocalDate.now().toString())
            add(text.removePrefix(typedPriority.orEmpty()))
            for (option in listOf(Option.Project, Option.Context)) {
                if (words.none { it.startsWith(option.prefix) }) values[option]?.let { add(option.prefix + it) }
            }
            if (words.none { it.startsWith("due:") }) values[Option.Date]?.let { add("due:$it") }
        }.joinToString(" ")
    }

    private fun add(page: Page, commands: FileCommands, added: (ULong) -> Unit, close: () -> Unit) {
        if (saving || field.text.isBlank()) return
        val source = page.text.orEmpty()
        val next = addTask(source, input())
        val previous = field
        val options = values.toMap()
        saving = true
        field = TextFieldValue()
        values.clear()
        commands.folder.ui.tasks.submit(page, source, next) { saved ->
            saving = false
            if (saved) {
                persist()
                added((next.count { it == '\n' } - 1).toULong())
                if (field.text.isEmpty()) close()
            } else {
                val restored = listOf(previous.text, field.text).filter(String::isNotEmpty).joinToString(" ")
                field = TextFieldValue(restored, TextRange(restored.length))
                values.putAll(options)
                persist()
                commands.notifyUser("Couldn’t add the task. Your draft is still here.")
            }
        }
    }

    private fun cancel(close: () -> Unit) {
        if (active != null) return open(null)
        field = TextFieldValue()
        values.clear()
        persist()
        close()
    }

    private fun open(option: Option?) {
        active = option
        query = ""
    }

    private fun choose(value: String) {
        val option = active ?: return
        if (value.isEmpty()) values.remove(option) else values[option] = value
        persist()
        open(null)
    }

    private fun label(option: Option): String {
        val value = values[option] ?: return option.label
        return when (option) {
            Option.Priority -> "Priority $value"
            Option.Date -> shortDate(value)
            else -> option.prefix + value
        }
    }

    private fun options(option: Option, rows: List<TaskRow>): Map<String, String> {
        val today = LocalDate.now()
        if (option == Option.Priority) return priorities.associateWith { it.ifEmpty { "–" } }
        if (option == Option.Date) return buildMap {
            put(today.toString(), "Today")
            put(today.plusDays(1).toString(), "Tomorrow")
            put(today.plusDays(7).toString(), "In 7 days")
            if (option in this@NewTaskDraft.values) put("", "Clear")
        }
        val typed = query.slug()
        val tags = rows.tags(option.prefix).map { it.drop(1) }
        return buildMap {
            if (typed.isNotEmpty() && typed !in tags) put(typed, "Create " + option.prefix + typed)
            tags.filter { it.contains(typed, ignoreCase = true) }.forEach { put(it, option.prefix + it) }
            if (option in this@NewTaskDraft.values) put("", "None")
        }
    }

    @Composable
    fun Composer(page: Page, rows: List<TaskRow>, added: (ULong) -> Unit, close: () -> Unit) {
        val commands = LocalFiles.current
        val focus = remember { FocusRequester() }
        val keyboard = LocalSoftwareKeyboardController.current
        val manager = LocalFocusManager.current
        val option = active
        val density = LocalDensity.current
        val ime = WindowInsets.ime
        val navigation = WindowInsets.navigationBars
        val calendar = option == Option.Date
        var reserved by remember { mutableStateOf(0.dp) }
        fun activate(next: Option?) {
            if (next == Option.Date) reserved = with(density) {
                (ime.getBottom(this) - navigation.getBottom(this)).coerceAtLeast(0).toDp()
            }
            open(next)
        }
        fun back() = if (option == null) close() else open(null)
        fun done(more: Boolean) {
            when {
                option == null -> add(page, commands, added, if (more) ({}) else close)
                query.slug().isNotEmpty() -> choose(query.slug())
                else -> open(null)
            }
        }
        androidx.activity.compose.BackHandler(onBack = ::back)
        LaunchedEffect(option) {
            if (option == Option.Date) {
                manager.clearFocus()
                keyboard?.hide()
            } else {
                focus.requestFocus()
                keyboard?.show()
                if (reserved > 0.dp) {
                    kotlinx.coroutines.withTimeoutOrNull(900) {
                        snapshotFlow { ime.getBottom(density) }.first { it >= navigation.getBottom(density) + with(density) { reserved.roundToPx() } }
                    }
                    reserved = 0.dp
                }
            }
        }
        val bottom = if (calendar || reserved > 0.dp) Modifier else Modifier.imePadding()
        Box(Modifier.fillMaxSize().navigationBarsPadding().then(bottom), contentAlignment = Alignment.BottomCenter) {
            Box(Modifier.matchParentSize().clickable(remember { MutableInteractionSource() }, indication = null, onClick = close))
            Column(Modifier.fillMaxWidth().background(colors.surface).padding(bottom = Tokens.fib8)) {
                Bubbles(option, ::label, ::activate) {
                    if (option != null) Choices(options(option, rows), values[option].orEmpty(), ::choose) { open(null) }
                }
                Row(Modifier.padding(horizontal = Tokens.fib13), horizontalArrangement = Arrangement.spacedBy(Tokens.fib8),
                    verticalAlignment = Alignment.CenterVertically) {
                    IconButton({ cancel(close) }) { PixelIcon("close", "Cancel") }
                    val modifier = Modifier.weight(1f).focusRequester(focus).shadow(Tokens.fib3, CircleShape)
                    Input(option, modifier) { done(true) }
                    FilledIconButton({ done(false) }, Modifier.size(Tokens.barAndroid),
                        enabled = option != null || !saving && field.text.isNotBlank()) {
                        PixelIcon("check", if (option == null) "Add Task" else "Done")
                    }
                }
                if (calendar) {
                    val size = if (reserved > 0.dp) Modifier.height(reserved) else Modifier
                    Surface(size.verticalScroll(rememberScrollState())) { TaskCalendar(values[Option.Date].orEmpty(), ::choose) }
                } else if (reserved > 0.dp) Spacer(Modifier.height(reserved))
            }
        }
    }

    @Composable
    private fun Input(option: Option?, modifier: Modifier, enter: () -> Unit) {
        val actions = androidx.compose.foundation.text.KeyboardActions(onDone = { enter() })
        val options = KeyboardOptions(imeAction = ImeAction.Done)
        when (option) {
            Option.Date -> Surface(modifier, shape = CircleShape) {
                Text(values[option] ?: "Choose a day", Modifier.padding(16.dp))
            }
            Option.Project, Option.Context -> TextField(query, { query = it }, modifier,
                placeholder = { Text(option.label + " name") }, prefix = { Text(option.prefix) },
                singleLine = true, shape = CircleShape, colors = findColors(), keyboardOptions = options, keyboardActions = actions)
            else -> TextField(field, { field = it; persist() }, modifier, placeholder = { Text("New Task") },
                singleLine = true, shape = CircleShape, colors = findColors(), keyboardOptions = options, keyboardActions = actions)
        }
    }
}

@Composable
fun NewTask(page: Page, rows: List<TaskRow>, added: (ULong) -> Unit, close: () -> Unit) {
    val folder = LocalFiles.current.folder
    val tree = folder.provider?.tree ?: return
    val context = LocalContext.current
    folder.ui.taskDrafts.getOrPut(page.entry.path) {
        NewTaskDraft(context.vaultState(tree), "task/" + page.entry.path)
    }.Composer(page, rows, added, close)
}

private val stretch = CubicBezierEasing(.22f, 1.28f, .36f, 1f)

@Composable
private fun Bubbles(
    active: Option?, label: (Option) -> String, open: (Option) -> Unit, choices: @Composable () -> Unit,
) {
    val progress by animateFloatAsState(if (active != null) 1f else 0f, tween(if (active != null) 420 else 380, easing = stretch))
    var last by remember { mutableStateOf(Option.Priority) }
    var origin by remember { mutableStateOf(0f to 0) }
    val color = if (colors.dark) colors.surfaceControl else colors.surfaceBar
    Box(Modifier.fillMaxWidth().padding(horizontal = Tokens.fib13, vertical = Tokens.fib8)) {
        if (active == null) Row(Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
            Option.entries.forEachIndexed { index, option ->
                var rect by remember { mutableStateOf(0f to 0) }
                Surface({ last = option; origin = rect; open(option) }, Modifier.onGloballyPositioned {
                    rect = it.positionInRoot().x to it.size.width
                }.reveal(index, 300, 70, 30), shape = CircleShape, color = color,
                    contentColor = colors.text, shadowElevation = Tokens.fib3) {
                    Box(Modifier.heightIn(min = Tokens.rowAndroid).padding(horizontal = Tokens.fib13), contentAlignment = Alignment.Center) {
                        Text(label(option), style = styles.ui)
                    }
                }
            }
        }
        var left by remember { mutableFloatStateOf(0f) }
        if (active != null || progress > .01f) {
            Surface(Modifier.fillMaxWidth().onGloballyPositioned { left = it.positionInRoot().x }
                .layout { measurable, constraints ->
                    val width = (origin.second + (constraints.maxWidth - origin.second) * progress).roundToInt().coerceAtLeast(1)
                    val content = measurable.measure(constraints.copy(minWidth = width, maxWidth = width))
                    layout(constraints.maxWidth, content.height) {
                        content.place(((origin.first - left) * (1f - progress)).roundToInt(), 0)
                    }
                }.height(Tokens.rowAndroid), shape = CircleShape, color = color, contentColor = colors.text,
                shadowElevation = Tokens.fib3) {
                if (active == null) Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Text(label(last), style = styles.ui, maxLines = 1)
                } else choices()
            }
        }
    }
}

@Composable
private fun Modifier.reveal(index: Int, duration: Int, delay: Int, step: Int): Modifier {
    val scale = remember { Animatable(0f) }
    LaunchedEffect(Unit) { scale.animateTo(1f, tween(duration, delay + index * step, stretch)) }
    return graphicsLayer {
        alpha = scale.value.coerceIn(0f, 1f)
        scaleX = .8f + .2f * scale.value
        scaleY = scaleX
    }
}

@Composable
private fun Choices(options: Map<String, String>, selected: String, pick: (String) -> Unit, cancel: () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        IconButton(cancel) { PixelIcon("chevron-left", "Back to task") }
        Row(Modifier.horizontalScroll(rememberScrollState()), verticalAlignment = Alignment.CenterVertically) {
            if (options.isEmpty()) Text("Enter a name", color = colors.textMuted)
            options.entries.forEachIndexed { i, (key, label) ->
                TextButton({ pick(key) }, Modifier.reveal(i.coerceAtMost(7), 260, 50, 22)
                    .defaultMinSize(minWidth = 44.dp), contentPadding = PaddingValues(horizontal = 8.dp),
                    colors = ButtonDefaults.textButtonColors(
                        containerColor = if (key == selected) colors.surfaceSunken else androidx.compose.ui.graphics.Color.Transparent,
                        contentColor = if (label.startsWith("Create ")) colors.textLink else colors.text)) {
                    Text(label, maxLines = 1)
                }
            }
        }
    }
}
