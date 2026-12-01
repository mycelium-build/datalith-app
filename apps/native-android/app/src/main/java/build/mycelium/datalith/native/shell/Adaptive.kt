package build.mycelium.datalith.native.shell

import android.app.Activity
import android.view.Window
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.material3.windowsizeclass.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.input.key.*
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.*
import androidx.compose.ui.window.*
import androidx.core.view.WindowCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.window.layout.FoldingFeature
import androidx.window.layout.WindowInfoTracker
import build.mycelium.datalith.native.theme.colors
import kotlinx.coroutines.flow.map

internal data class WindowLayout(val width: WindowWidthSizeClass, val hinge: FoldingFeature?) {
    val book
        get() = hinge?.orientation == FoldingFeature.Orientation.VERTICAL

    val tabletop
        get() = hinge?.orientation == FoldingFeature.Orientation.HORIZONTAL

    val wide
        get() = book || (!tabletop && width != WindowWidthSizeClass.Compact)
}

internal val LocalWindowLayout = staticCompositionLocalOf {
    WindowLayout(WindowWidthSizeClass.Compact, null)
}

@OptIn(ExperimentalMaterial3WindowSizeClassApi::class)
@Composable
internal fun AdaptiveWindow(activity: Activity, content: @Composable () -> Unit) {
    val width = calculateWindowSizeClass(activity).widthSizeClass
    val folds =
        remember(activity) {
            WindowInfoTracker.getOrCreate(activity).windowLayoutInfo(activity).map { info ->
                info.displayFeatures.filterIsInstance<FoldingFeature>().firstOrNull {
                    it.isSeparating || it.state == FoldingFeature.State.HALF_OPENED
                }
            }
        }
    val hinge by folds.collectAsStateWithLifecycle(null)
    CompositionLocalProvider(
        LocalWindowLayout provides WindowLayout(width, hinge),
        content = content,
    )
}

internal fun Window.systemBarIcons(statusLight: Boolean, navLight: Boolean) {
    WindowCompat.getInsetsController(this, decorView).apply {
        isAppearanceLightStatusBars = statusLight
        isAppearanceLightNavigationBars = navLight
    }
}

@Composable
private fun ModalWindow(dismiss: () -> Unit) {
    val view = LocalView.current
    val window =
        generateSequence(view) { it.parent as? android.view.View }
            .filterIsInstance<DialogWindowProvider>()
            .firstOrNull()
            ?.window ?: return
    val close by rememberUpdatedState(dismiss)
    DisposableEffect(window) {
        val original = window.callback
        val callback =
            object : Window.Callback by original {
                override fun dispatchKeyEvent(event: android.view.KeyEvent): Boolean {
                    if (event.keyCode != android.view.KeyEvent.KEYCODE_ESCAPE)
                        return original.dispatchKeyEvent(event)
                    if (event.action == android.view.KeyEvent.ACTION_DOWN && event.repeatCount == 0)
                        close()
                    return true
                }
            }
        window.callback = callback
        onDispose { if (window.callback === callback) window.callback = original }
    }
    val surface = colors.bg
    val light = Color.Black.copy(alpha = .32f).compositeOver(surface).luminance() > .179f
    SideEffect { window.systemBarIcons(light, surface.luminance() > .179f) }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun AdaptiveSheet(
    onDismissRequest: () -> Unit,
    sheetState: SheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
    content: @Composable ColumnScope.() -> Unit,
) {
    val layout = LocalWindowLayout.current
    val saved = rememberSaveableStateHolder()
    val body: @Composable ColumnScope.() -> Unit = {
        ModalWindow(onDismissRequest)
        val escape: (KeyEvent) -> Boolean = { event ->
            if (event.key != Key.Escape) false
            else {
                if (event.type == KeyEventType.KeyDown) onDismissRequest()
                true
            }
        }
        Column(Modifier.onPreInterceptKeyBeforeSoftKeyboard(escape).onPreviewKeyEvent(escape)) {
            saved.SaveableStateProvider("body") { content() }
        }
    }
    if (layout.wide || layout.tabletop) {
        Dialog(
            onDismissRequest,
            DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
        ) {
            val density = LocalDensity.current
            val bounds = layout.hinge?.bounds
            // A modal lives in the document pane and stays clear of the fold.
            BoxWithConstraints(Modifier.fillMaxSize()) {
                val pane =
                    when {
                        layout.book && bounds != null ->
                            Modifier.padding(start = with(density) { bounds.right.toDp() })
                        layout.tabletop && bounds != null ->
                            Modifier.height(with(density) { bounds.top.toDp() })
                        else -> Modifier
                    }
                // Outside dismissal is explicit for this full-window dialog.
                Box(
                    Modifier.fillMaxSize().pointerInput(onDismissRequest) {
                        detectTapGestures { onDismissRequest() }
                    }
                )
                Box(
                    pane.fillMaxSize().safeDrawingPadding().imePadding().padding(16.dp),
                    contentAlignment = androidx.compose.ui.Alignment.Center,
                ) {
                    Surface(
                        Modifier.widthIn(max = 560.dp).fillMaxWidth(),
                        shape = RoundedCornerShape(16.dp),
                        color = colors.bg,
                    ) {
                        Column(content = body)
                    }
                }
            }
        }
    } else {
        ModalBottomSheet(
            onDismissRequest,
            sheetState = sheetState,
            containerColor = colors.bg,
            scrimColor = Color.Black.copy(alpha = .32f),
            dragHandle = {
                BottomSheetDefaults.DragHandle(width = 32.dp, height = 4.dp, color = colors.faint)
            },
            content = body,
        )
    }
}
