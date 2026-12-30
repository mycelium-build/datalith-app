package build.mycelium.datalith

import android.content.SharedPreferences
import androidx.compose.runtime.*
import androidx.core.content.edit
import build.mycelium.datalith.core.*
import java.time.LocalDate
import org.json.JSONArray
import org.json.JSONObject

internal data class TaskFields(
    val title: String = "", val priority: String = "", val due: String = "",
    val project: String = "", val context: String = "",
) {
    fun body(extra: List<String> = emptyList(), editing: Boolean = false): String {
        val text = title.trim()
        val words = text.split(Regex("\\s+"))
        return buildList {
            add(text)
            if (project.isNotEmpty() && (editing || words.none { it.startsWith('+') })) add("+$project")
            if (context.isNotEmpty() && (editing || words.none { it.startsWith('@') })) add("@$context")
            if (due.isNotEmpty() && words.none { it.startsWith("due:") }) add("due:$due")
            addAll(extra)
        }.joinToString(" ").trim()
    }

    fun newTask(today: String): String {
        val text = body()
        val typed = Regex("^\\([A-Z]\\) ").find(text)?.value
        val prefix = typed ?: priority.takeIf { it.isNotEmpty() }?.let { "($it) " }.orEmpty()
        return prefix + today + " " + text.removePrefix(typed.orEmpty())
    }
}

private val extension = Regex("""[a-zA-Z][\w-]*:[^/\s]\S*""")

private class AuthoredTask(source: String, row: TaskRow) {
    private val words = (taskDescription(source, row.line) ?: row.description).split(Regex("\\s+"))
    private val project = words.indexOfFirst { it.startsWith('+') && it.length > 1 }
    private val context = words.indexOfFirst { it.startsWith('@') && it.length > 1 }
    private val metadata = words.filter { it.matches(extension) }
    private val text = words.filterIndexed { i, word -> i != project && i != context && word !in metadata }
    val fields = TaskFields(text.joinToString(" "), row.priority, row.due,
        words.getOrNull(project).orEmpty().drop(1), words.getOrNull(context).orEmpty().drop(1))

    fun apply(source: String, line: ULong, next: TaskFields): String? {
        var result = source
        if (next.title != fields.title || next.project != fields.project || next.context != fields.context) {
            val body = next.copy(due = "").body(metadata, editing = true)
            result = setTaskDescription(result, line, body) ?: return null
        }
        if (next.priority != fields.priority) result = setTaskPriority(result, line, next.priority) ?: return null
        if (next.due != fields.due) result = setTaskDue(result, line, next.due) ?: return null
        return result
    }
}

internal fun matchingDeletion(original: TaskDeletion, line: ULong, current: String): TaskDeletion? {
    val index = unchangedTaskLine(original.original, line, current) ?: return null
    val next = deleteTask(current, index) ?: return null
    fun removed(deletion: TaskDeletion): List<String> {
        val lines = deletion.original.lines()
        return deletion.removed.map { lines[it.toInt()] }
    }
    return next.takeIf { removed(original) == removed(it) }
}

internal fun childPosition(source: String, line: ULong) = deleteTask(source, line)?.removed?.lastOrNull()?.plus(1uL)

private fun appendChild(source: String, parent: ULong, index: ULong, fields: TaskFields, today: String): String? {
    val first = addSubtask(source, parent, today, fields.body()) ?: return null
    val result = if (index == parent + 1uL) first else {
        val lines = source.split('\n').toMutableList()
        val child = first.lineSequence().elementAt(parent.toInt() + 1)
        val suffix = if ("\r\n" in source) "\r" else ""
        if (index.toInt() == lines.size) {
            lines[lines.lastIndex] += suffix
            lines.add("")
        }
        lines.add(index.toInt(), child + suffix)
        lines.joinToString("\n")
    }
    return if (fields.priority.isEmpty()) result else setTaskPriority(result, index, fields.priority)
}

internal class TaskForm(
    val page: Page, val row: TaskRow?, private val writes: TaskWrites, val child: Boolean = false,
    private val prefs: SharedPreferences? = null, private val close: () -> Unit,
) {
    private var source = page.text.orEmpty()
    var line = row?.line
        private set
    val editing get() = row != null && !child
    private val original = row?.takeUnless { child }?.let { AuthoredTask(source, it) }
    private val initial = original?.fields ?: TaskFields()
    private val key = "task/" + page.entry.path
    var fields by mutableStateOf(initial)
    var error by mutableStateOf<String?>(null)
    var busy by mutableStateOf(false)
        private set
    var recovered = false
    private var closed = false
    private val hasDraft get() = fields != initial || query.isNotEmpty()
    var option by mutableStateOf<Option?>(null)
        private set
    var query by mutableStateOf("")
        private set

    fun open(value: Option?, name: String = "") {
        if (busy || closed) return
        option = value
        query = name
        persist()
    }

    fun update(next: TaskFields) {
        if (busy || closed) return
        fields = next
        persist()
    }

    private fun persist(result: String? = null) {
        if (closed || prefs == null) return
        val draft = JSONObject().put("text", fields.title).put("Priority", fields.priority)
            .put("Project", fields.project).put("Context", fields.context).put("Date", fields.due)
            .put("recovered", recovered).put("child", child).put("option", option?.name).put("query", query)
        line?.let { draft.put("line", it.toLong()).put("raw", source.lineSequence().elementAt(it.toInt())) }
        if (result != null) draft.put("result", digest(result.toByteArray()))
        prefs.edit { putString(key, if (hasDraft || result != null) draft.toString() else null) }
    }

    private fun rebase(deleting: Boolean): Boolean {
        val current = page.text ?: return false
        if (current == source) return true
        line?.let { line = locate(current, it, deleting) ?: return false }
        source = current
        return true
    }

    private fun locate(current: String, previous: ULong, deleting: Boolean): ULong? {
        if (!deleting) return unchangedTaskLine(source, previous, current)
        val old = deleteTask(source, previous) ?: return null
        return matchingDeletion(old, previous, current)?.removed?.firstOrNull()
    }

    private fun revision(): (String) -> Pair<String, ULong?>? {
        val before = source
        val target = line
        val next = fields
        val today = LocalDate.now().toString()
        return fun(current: String): Pair<String, ULong?>? {
            if (target == null) {
                val result = addTask(current, next.newTask(today))
                return result to (result.count { it == '\n' } - 1).toULong()
            }
            val at = unchangedTaskLine(before, target, current) ?: return null
            if (!child) return (original?.apply(current, at, next) ?: return null) to null
            val index = childPosition(current, at) ?: return null
            return (appendChild(current, at, index, next, today) ?: return null) to index
        }
    }

    fun save(finish: Boolean, saved: (ULong?) -> Unit = {}) {
        if (busy || closed) return
        if (fields == initial || !editing && fields.title.isBlank()) {
            if (finish) discard()
            saved(null)
            return
        }
        if (fields.title.isBlank() && initial.title.isNotBlank()) {
            error = "Enter a task description."
            return
        }
        if (!rebase(false)) return changed()
        val revise = revision()
        var revision = revise(source) ?: return fail()
        persist(revision.first)
        busy = true
        writes.submit(page, source, revision.first, { latest ->
            revise(latest)?.also { revision = it }?.first
        }) { success ->
            busy = false
            if (success) {
                if (finish) discard() else {
                    val updated = revision.first
                    line = line?.let { unchangedTaskLine(source, it, updated) ?: it }
                    source = updated
                    fields = initial
                    error = null
                    persist()
                }
                saved(revision.second)
            } else fail()
        }
    }

    private fun fail() { error = "Couldn’t save. Your changes are still here." }
    private fun changed() { error = "This task changed elsewhere. Your draft is still here." }

    fun discard() {
        if (busy || closed) return
        closed = true
        prefs?.edit { remove(key) }
        close()
    }

    fun delete() {
        if (busy || closed || row == null) return
        if (!rebase(true)) return changed()
        busy = true
        writes.delete(page, source, row.copy(line = checkNotNull(line))) { saved ->
            busy = false
            if (saved) discard()
            else fail()
        }
    }
}

internal class TaskEditor(private val page: Page, private val folder: Folder) {
    private val prefs = folder.provider?.state
    var form by mutableStateOf<TaskForm?>(null)
        private set
    var added by mutableStateOf<ULong?>(null)

    private val key = "task/" + page.entry.path
    private val hidden = "hidden/$key"

    init { if (folder.writable) prefs?.getString(key, null)?.let { restore(JSONObject(it)) } }

    private fun start(row: TaskRow?, child: Boolean = false): TaskForm {
        val next = TaskForm(page, row, folder.ui.tasks, child, prefs) { form = null }
        form = next
        return next
    }

    private fun restore(draft: JSONObject) {
        val source = page.text ?: return
        if (draft.has("result") && draft.getString("result") == digest(source.toByteArray())) {
            prefs?.edit { remove(key) }
            return
        }
        val row = if (draft.has("line")) matchingRow(source, draft) else null
        val next = start(row, row != null && draft.optBoolean("child"))
        if (row == null && (draft.has("line") || draft.optBoolean("recovered"))) {
            next.recovered = true
            next.error = "The original task changed. This draft will create a new task."
        }
        val option = Option.entries.find { it.name == draft.optString("option") }
        next.update(TaskFields(draft.optString("text"), draft.optString("Priority"), draft.optString("Date"),
            draft.optString("Project"), draft.optString("Context")))
        next.open(option, draft.optString("query"))
    }

    private fun matchingRow(source: String, draft: JSONObject): TaskRow? {
        val raw = draft.getString("raw")
        val lines = source.lines()
        val index = draft.getInt("line").takeIf { lines.getOrNull(it) == raw }
            ?: lines.indices.singleOrNull { lines[it] == raw } ?: return null
        return tasks(source, TextKey.ALL, "", TextKey.FILE_ORDER, false, "").rows.find { it.line.toInt() == index }
    }

    private fun hiddenDrafts() = JSONArray(prefs?.getString(hidden, null) ?: "[]")

    fun hide() {
        if (form?.busy != false) return
        prefs?.getString(key, null)?.let {
            val drafts = hiddenDrafts().put(JSONObject(it))
            prefs.edit { putString(hidden, drafts.toString()); remove(key) }
        }
        form = null
    }

    private fun reopen(row: TaskRow?) {
        val drafts = hiddenDrafts()
        val index = (drafts.length() - 1 downTo 0).firstOrNull {
            val draft = drafts.getJSONObject(it)
            row == null || draft.has("line") && matchingRow(page.text.orEmpty(), draft)?.line == row.line
        }
        if (index == null) start(row) else {
            restore(drafts.remove(index) as JSONObject)
            prefs?.edit { putString(hidden, drafts.toString()) }
        }
    }

    fun select(row: TaskRow? = null) {
        val current = form
        if (current == null) {
            reopen(row)
        } else when {
            row == null && current.row == null -> keep()
            row == null -> keep { start(null) }
            current.line != row.line || current.child -> onRow(row) { start(it) }
            current.option != null -> current.open(null)
        }
    }

    private fun onRow(row: TaskRow, action: (TaskRow) -> Unit) {
        val current = form
        if (current == null) action(row)
        else current.save(true) { inserted ->
            val moved = inserted != null && inserted <= row.line
            action(if (moved) row.copy(line = row.line + 1uL) else row)
        }
    }

    fun toggle(row: TaskRow) {
        onRow(row) { target ->
            val today = LocalDate.now().toString()
            folder.ui.tasks.change(page, target.line) { source, line -> toggleTask(source, line, today) }
        }
    }

    fun subtask() {
        val current = form ?: return
        keep {
            val updated = tasks(page.text.orEmpty(), TextKey.ALL, "", TextKey.FILE_ORDER, false, "").rows
                .find { it.line == current.line }
            if (updated != null) start(updated, true)
        }
    }

    fun keep(more: Boolean = false, after: () -> Unit = {}) {
        val current = form
        if (current == null) after()
        else current.save(!more) {
            if (it != null) added = it
            after()
        }
    }
}
