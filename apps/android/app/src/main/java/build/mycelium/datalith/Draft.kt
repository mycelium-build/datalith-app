package build.mycelium.datalith

import android.content.Context
import android.net.Uri
import androidx.compose.ui.text.TextRange
import androidx.compose.foundation.text.input.InputTransformation
import androidx.compose.foundation.text.input.TextFieldState
import build.mycelium.datalith.core.*
import java.io.File
import java.io.IOException
import org.json.JSONArray
import org.json.JSONObject

internal enum class Input { NOTE, NAME, TASK, ADD, SUBTASK, CELL, CHANGE }

internal data class Draft(
    val path: String, val expected: String, val value: String, val input: Input,
    val line: ULong? = null, val date: String? = null, val property: String? = null, val saving: String? = null,
    val queued: List<String> = emptyList(),
    val renamingTo: String? = null, // Pre-direct-creation journals only.
    val body: String? = null, // Retained while correcting a refused title.
) {
    // A task sheet uses the notes writer with a source line. TASK is the old raw-line journal.
    val taskSheet get() = input == Input.NOTE && line != null

    fun document() = when (input) {
        Input.CELL -> requireNotNull(property) + "\n\n" + value
        Input.ADD -> addTask(queued.fold(expected, ::addTask), value)
        Input.SUBTASK -> requireNotNull(addSubtask(expected, requireNotNull(line), requireNotNull(date), value)) {
            text(TextKey.TASK_EDIT_FAILED)
        }
        Input.TASK -> {
            require(value.isNotBlank() && '\n' !in value && '\r' !in value)
            editTask(expected, requireNotNull(line), value)
        }
        else -> value
    }
}

// A pending creation may outlive its editor while the next file is being edited.
// Commit locally before returning from the input callback, even when the provider is still saving.
internal class DraftFile(context: Context, tree: Uri, creation: Boolean = false) {
    private val root = File(context.filesDir, "mobile-recovery")
    private val conflicts = File(root, "conflicts")
    private val file = File(root, "drafts/" + digest(tree.toString().toByteArray()) + if (creation) ".creating" else ".draft")
    private val local = File(context.noBackupFilesDir, file.name + ".local")
    val restored get() = !local.exists()

    // Only the provider that created this exact name can authorize a resumed write.
    fun created(path: String) = local.exists() && local.readText() == path

    fun recordCreation(path: String) {
        local.outputStream().use {
            it.write(path.toByteArray())
            it.fd.sync()
        }
    }

    companion object {
        private val legacy = Regex("[0-9a-f]{64}[.]draft([.]new|[.].+[.]json)?")

        @Synchronized
        fun migrate(context: Context) {
            val root = File(context.filesDir, "mobile-recovery")
            val drafts = File(root, "drafts")
            val conflicts = File(root, "conflicts")
            for (dir in listOf(drafts, conflicts)) {
                if (!dir.mkdirs() && !dir.isDirectory) throw IOException(dir.name)
            }
            val old = context.noBackupFilesDir
            for (source in old.listFiles() ?: throw IOException(old.name)) {
                if (!legacy.matches(source.name) || !source.isFile) continue
                val active = File(drafts, source.name)
                val destination = if (source.extension == "draft" && !active.exists()) {
                    File(old, source.name + ".local").createNewFile()
                    active
                } else {
                    val original = source.name.substringBefore(".draft") + ".draft."
                    File(conflicts, original + java.util.UUID.randomUUID() + ".json")
                }
                // Atomic within the private data volume. On interruption the next pass sees either location.
                if (destination.exists() || !source.renameTo(destination)) throw IOException(source.name)
            }
        }
    }
    private val prefix = file.name + "."

    fun quarantine() {
        val copy = File(conflicts, prefix + java.util.UUID.randomUUID() + ".json")
        if (!file.renameTo(copy)) throw IOException(file.name)
    }

    fun damaged(includeCurrent: Boolean = false): List<RecoveryCopy> {
        val files = conflicts.listFiles() ?: throw IOException(conflicts.name)
        return (files.filter { it.name.startsWith(prefix) && it.extension == "json" } +
            listOfNotNull(file.takeIf { includeCurrent && it.exists() })).map { RecoveryCopy(it.name, it.path, true) }
    }

    fun read(): Draft? {
        if (!file.exists()) return null
        val data = JSONObject(file.readBytes().decodeToString(throwOnInvalidSequence = true))
        return Draft(data.getString("path"), data.getString("expected"), data.getString("value"),
            Input.valueOf(data.getString("input")), data.optString("line").toULongOrNull(),
            data.optString("date").ifEmpty { null }, data.optString("property").ifEmpty { null },
            if (data.has("saving")) data.getString("saving") else null,
            data.optJSONArray("queued")?.let { lines -> List(lines.length()) { lines.getString(it) } }.orEmpty(),
            data.optString("renamingTo").ifEmpty { null }, data.optString("body").ifEmpty { null })
    }

    fun write(draft: Draft) = synchronized(Companion) {
        val temp = File(local.parentFile, file.name + ".new")
        if (!file.exists()) local.writeBytes(byteArrayOf())
        val bytes = JSONObject().put("path", draft.path).put("expected", draft.expected)
            .put("input", draft.input.name).put("line", draft.line?.toString()).put("date", draft.date)
            .put("property", draft.property).put("saving", draft.saving?.takeUnless { it == draft.value })
            .put("renamingTo", draft.renamingTo).put("body", draft.body)
            .put("queued", draft.queued.takeIf { it.isNotEmpty() }?.let { JSONArray(it) })
            .put("value", draft.value).toString().toByteArray()
        temp.outputStream().use {
            it.write(bytes)
            it.fd.sync()
        }
        if (!temp.renameTo(file)) throw IOException(file.name)
    }

    fun clear() {
        if (!file.delete() && file.exists()) throw IOException(file.name)
        if (!local.delete() && local.exists()) throw IOException(local.name)
    }
}

internal class Editor(initial: String, selection: TextRange, val markdown: Boolean, private val changed: (String) -> Unit) {
    val field = TextFieldState(initial, selection)
    var newNote = false
    val canUndo get() = field.undoState.canUndo
    val canRedo get() = field.undoState.canRedo
    val input = InputTransformation {
        if (changes.changeCount > 0) {
            if (markdown && originalSelection.collapsed && changes.changeCount == 1) {
                val range = changes.getRange(0)
                val old = changes.getOriginalRange(0)
                if (old == originalSelection && range.length == 1 && asCharSequence()[range.start] == '\n') {
                    continueList(originalText.toString(), originalSelection.start.toUInt())?.let { change ->
                        replace(0, length, change.source)
                        this.selection = TextRange(change.start.toInt(), change.end.toInt())
                    }
                }
            }
            changed(asCharSequence().toString())
        }
    }

    fun sync() = changed(field.text.toString())

    fun undo() {
        field.undoState.undo()
        sync()
    }

    fun redo() {
        field.undoState.redo()
        sync()
    }

    fun apply(change: EditorChange) {
        field.edit {
            replace(0, length, change.source)
            this.selection = TextRange(change.start.toInt(), change.end.toInt())
        }
        sync()
    }
}
