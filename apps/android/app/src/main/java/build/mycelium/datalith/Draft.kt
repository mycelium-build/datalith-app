package build.mycelium.datalith

import android.net.Uri
import androidx.compose.ui.text.TextRange
import androidx.compose.foundation.text.input.InputTransformation
import androidx.compose.foundation.text.input.TextFieldState
import build.mycelium.datalith.core.*
import java.io.File
import java.io.IOException
import org.json.JSONObject

internal enum class Input { NOTE, NAME, TASK, ADD, SUBTASK, CELL, CHANGE }

internal data class Draft(
    val path: String, val expected: String, val value: String, val input: Input,
    val line: ULong? = null, val date: String? = null, val property: String? = null,
) {
    fun document() = when (input) {
        Input.CELL -> requireNotNull(property) + "\n\n" + value
        Input.ADD -> addTask(expected, value)
        Input.SUBTASK -> requireNotNull(addSubtask(expected, requireNotNull(line), requireNotNull(date), value)) {
            text(TextKey.TASK_EDIT_FAILED)
        }
        Input.TASK -> editTask(expected, requireNotNull(line), value)
        else -> value
    }
}

// One editor per tree. A new editor can take its place only after a flush or explicit discard.
// Commit locally before returning from the input callback, even when the provider is still saving.
internal class DraftFile(root: File, tree: Uri) {
    private val file = File(root, digest(tree.toString().toByteArray()) + ".draft")
    private val prefix = file.name + "."

    fun quarantine() {
        val copy = File(file.parentFile, prefix + java.util.UUID.randomUUID() + ".json")
        if (!file.renameTo(copy)) throw IOException(file.name)
    }

    fun damaged(includeCurrent: Boolean = false): List<RecoveryCopy> {
        val files = file.parentFile?.listFiles() ?: throw IOException(file.name)
        return files.filter { (includeCurrent && it == file) || (it.name.startsWith(prefix) && it.extension == "json") }
            .map { RecoveryCopy(it.name, it.path, true) }
    }

    fun read(): Draft? {
        if (!file.exists()) return null
        val data = JSONObject(file.readBytes().decodeToString(throwOnInvalidSequence = true))
        return Draft(data.getString("path"), data.getString("expected"), data.getString("value"),
            Input.valueOf(data.getString("input")), data.optString("line").toULongOrNull(),
            data.optString("date").ifEmpty { null }, data.optString("property").ifEmpty { null })
    }

    fun write(draft: Draft) {
        val temp = File(file.path + ".new")
        val bytes = JSONObject().put("path", draft.path).put("expected", draft.expected)
            .put("input", draft.input.name).put("line", draft.line?.toString()).put("date", draft.date)
            .put("property", draft.property).put("value", draft.value).toString().toByteArray()
        temp.outputStream().use {
            it.write(bytes)
            it.fd.sync()
        }
        if (!temp.renameTo(file)) throw IOException(file.name)
    }

    fun clear() {
        if (!file.delete() && file.exists()) throw IOException(file.name)
    }
}

internal class Editor(initial: String, selection: TextRange, val markdown: Boolean, private val changed: (String) -> Unit) {
    val field = TextFieldState(initial, selection)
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
