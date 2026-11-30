package build.mycelium.datalith.native.workspace

import uniffi.datalith_android_ffi.TodoChange
import uniffi.datalith_android_ffi.TodoQuery

/** IDs refer to source order. Keep other collapsed branches attached to their tasks. */
internal fun TodoQuery.afterTaskEdit(id: Int?, change: TodoChange): TodoQuery {
    if (id == null) return this
    val inserted = change.focus
    val removed = change.deletion?.removed
    val next =
        when {
            inserted != null ->
                collapsed.filter { it != id }.map { if (it >= inserted) it + 1 else it }
            removed != null ->
                collapsed
                    .filterNot { it in id until id + removed }
                    .map { if (it >= id + removed) it - removed else it }
            else -> return this
        }
    return copy(collapsed = next)
}
