package build.mycelium.datalith

internal fun <T : Any> MutableMap<String, T>.replaceChildren(prefix: String, fresh: Map<String, T>) {
    // A changed directory ID invalidates all handles below that directory.
    keys.removeAll { path ->
        if (!path.startsWith(prefix)) return@removeAll false
        val slash = path.indexOf('/', prefix.length)
        val child = if (slash < 0) path else path.substring(0, slash)
        val previous = get(child)
        previous == null || previous != fresh[child]
    }
    putAll(fresh)
}

// A directory move can invalidate every opaque handle below it.
internal fun <T> MutableMap<String, T>.relocate(from: String, to: String, moved: T, resolve: (String) -> T) {
    val descendants = keys.filter { it.startsWith("$from/") }.sortedBy { it.length }
    remove(from)
    put(to, moved)
    for (old in descendants) {
        val path = to + old.removePrefix(from)
        remove(old)
        put(path, resolve(path))
    }
}
