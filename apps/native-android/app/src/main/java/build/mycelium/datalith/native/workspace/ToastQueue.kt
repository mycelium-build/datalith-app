package build.mycelium.datalith.native.workspace

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow

enum class ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

class Notice(
    val message: String,
    val kind: ToastKind = ToastKind.Info,
    val label: String? = null,
    val activate: () -> Unit = {},
    val release: () -> Unit = {},
) {
    val duration = if (kind == ToastKind.Error || label != null) 8000L else 5000L
    var remaining = duration
        internal set
}

/** Owned by the UI thread. Each visible action retains its own undo resource. */
class ToastQueue {
    private val current = MutableStateFlow<List<Notice>>(emptyList())
    val notices = current.asStateFlow()

    fun add(notice: Notice) {
        if (current.value.size == 3) dismiss(current.value.first())
        current.value += notice
    }

    fun dismiss(notice: Notice, activate: Boolean = false) {
        if (notice !in current.value) return
        current.value -= notice
        try {
            if (activate) notice.activate()
        } finally {
            notice.release()
        }
    }

    fun clear() = current.value.forEach { dismiss(it) }
}
