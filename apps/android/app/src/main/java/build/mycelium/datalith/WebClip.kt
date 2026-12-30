package build.mycelium.datalith

import android.annotation.SuppressLint
import android.content.Context
import android.webkit.*
import java.net.URI
import java.util.UUID
import kotlin.coroutines.resume
import kotlinx.coroutines.*
import org.json.JSONObject

internal data class WebClip(val title: String, val properties: Map<String, String>, val content: String)

private val propertyNames = listOf("author", "created", "description", "image", "source", "tags", "title")

private fun JSONObject.string(key: String) = (get(key) as String).also { require('\u0000' !in it) }

private fun parseClip(json: String, page: URI): WebClip? {
    val result = JSONObject(json)
    require(webAddress(result.string("url")) == page)
    val properties = result.optJSONObject("properties") ?: return null
    val fields = propertyNames.associateWith { properties.string(it) }
    val title = result.string("title")
    val content = result.string("content")
    require(content.isNotBlank() && content.toByteArray().size <= 4_000_000)
    require(content.length + title.length + fields.values.sumOf { it.length } <= 2_000_000)
    return WebClip(title, fields, content)
}

private class PageClient(private val page: WebResource) : WebViewClient() {
    val loaded = CompletableDeferred<Unit>()
    private val address = page.uri.toASCIIString().substringBefore('#')
    val requests = SupervisorJob()
    private val policy = "default-src 'none'; script-src 'self' 'unsafe-inline'; connect-src 'self'; style-src 'unsafe-inline'; " +
        "base-uri 'self'; form-action 'none'; frame-src 'none'; worker-src 'none'"

    override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) = true

    override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse {
        val uri = webAddress(request.url.toString())
        if (request.method != "GET" || uri == null || uri.scheme != page.uri.scheme ||
            uri.rawAuthority != page.uri.rawAuthority) return blocked()
        val resource = if (request.isForMainFrame) {
            if (uri.toASCIIString().substringBefore('#') != address) return blocked()
            page
        } else scriptOrData(uri) ?: return blocked()
        return WebResourceResponse(resource.type, resource.encoding ?: "UTF-8", 200, "OK",
            mapOf("Content-Security-Policy" to policy, "Cache-Control" to "no-store"), resource.bytes.inputStream())
    }

    private fun blocked() = WebResourceResponse("text/plain", "utf-8", 403, "Blocked", emptyMap(), null)

    // WebView dispatches intercepted requests on a worker and expects a synchronous response.
    private fun scriptOrData(uri: URI): WebResource? = runCatching {
        runBlocking(requests) {
            webResource(uri, 2_000_000, redirects = false) {
                it == "text/javascript" || it == "application/javascript" || it == "application/json"
            }
        }
    }.getOrNull()

    override fun onPageFinished(view: WebView, url: String) {
        if (url.substringBefore('#') == address) loaded.complete(Unit)
    }

    override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
        loaded.completeExceptionally(IllegalStateException("Page closed"))
        return true
    }
}

private suspend fun WebView.evaluate(script: String): String = suspendCancellableCoroutine { answer ->
    evaluateJavascript(script) { value -> answer.resume(value ?: "null") }
}

private suspend fun WebView.capture(script: String, address: URI): WebClip? {
    val key = "window['" + UUID.randomUUID() + "']"
    evaluate("""
        (async function() {
            $script
            $key = await ExtensionPreprocessingJS.capture();
        })().catch(() => { $key = false; }); void 0
    """)
    while (true) {
        delay(50)
        val result = evaluate(key)
        if (result != "null") return parseClip(result, address)
    }
}

@SuppressLint("SetJavaScriptEnabled")
internal suspend fun extractPage(context: Context, page: WebResource): WebClip? {
    val script = withContext(Dispatchers.IO) {
        context.assets.open("PageMetadata.js").bufferedReader().use { it.readText() }
    }
    val client = PageClient(page)
    val web = WebView(context)
    try {
        CookieManager.getInstance().setAcceptCookie(false)
        web.webViewClient = client
        with(web.settings) {
            allowFileAccess = false
            allowContentAccess = false
            loadsImagesAutomatically = false
            blockNetworkImage = true
            cacheMode = WebSettings.LOAD_NO_CACHE
            javaScriptEnabled = true
        }
        web.loadUrl(page.uri.toASCIIString())
        client.loaded.await()
        return web.capture(script, page.uri)
    } finally {
        client.requests.cancel()
        web.destroy()
    }
}

internal suspend fun captureWebPage(context: Context, address: URI): WebClip? = withTimeoutOrNull(15_000) {
    try {
        val page = webResource(address, 8_000_000) { it == "text/html" || it == "application/xhtml+xml" }
        extractPage(context, page)
    } catch (cancel: CancellationException) {
        throw cancel
    } catch (_: Exception) {
        null
    }
}
