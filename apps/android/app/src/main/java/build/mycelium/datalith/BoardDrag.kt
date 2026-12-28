package build.mycelium.datalith

import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.layout.*
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.BaseRecord
import kotlin.math.abs
import kotlinx.coroutines.launch

private class BoardCard(val row: BaseRecord, val destinations: Set<Int>, val menu: () -> Unit) {
    var layout: LayoutCoordinates? = null
}

private class Lift(val card: BoardCard, val start: Offset, val origin: Offset, val width: Int) {
    var pointer by mutableStateOf(start)
    var moved by mutableStateOf(false)
}

class BoardDrag(private val scroll: LazyListState, private val actions: BaseActions) {
    private val cards = mutableSetOf<BoardCard>()
    private var board: LayoutCoordinates? = null
    private var lift by mutableStateOf<Lift?>(null)
    val target by derivedStateOf {
        val drag = lift?.takeIf { it.moved } ?: return@derivedStateOf null
        val layout = scroll.layoutInfo
        val x = drag.pointer.x + layout.viewportStartOffset
        layout.visibleItemsInfo.firstOrNull { x >= it.offset && x < it.offset + it.size }
            ?.index?.takeIf { it in drag.card.destinations }
    }

    @Composable
    fun cardModifier(row: BaseRecord, destinations: Set<Int>, menu: () -> Unit): Modifier {
        if (destinations.isEmpty()) return Modifier
        val card = remember(this, row) { BoardCard(row, destinations, menu) }
        DisposableEffect(card) {
            cards.add(card)
            onDispose { cards.remove(card) }
        }
        return Modifier.onGloballyPositioned { card.layout = it }
            .graphicsLayer { alpha = if (lift?.card === card) .25f else 1f }
            .semantics { onLongClick("Move card") { menu(); true } }
    }

    @Composable
    fun boardModifier(): Modifier {
        val find = LocalFind.current
        val scope = rememberCoroutineScope()
        return Modifier.onGloballyPositioned { board = it }.pointerInput(this@BoardDrag) {
            awaitEachGesture {
                val down = awaitFirstDown(false, PointerEventPass.Initial)
                val drag = hit(down.position) ?: return@awaitEachGesture
                if (!held(down)) return@awaitEachGesture
                val origin = scroll.firstVisibleItemIndex
                lift = drag
                find.childScrolling = true
                try {
                    val released = carry(drag)
                    val destination = target.takeIf { released }
                    if (released && !drag.moved) drag.card.menu()
                    if (destination != null) actions.move(drag.card.row, destination) {
                        scope.launch { scroll.animateScrollToItem(origin) }
                    }
                    if (drag.moved) scope.launch { scroll.animateScrollToItem(destination ?: origin) }
                } finally {
                    lift = null
                }
            }
        }
    }

    private fun hit(point: Offset): Lift? {
        val parent = board ?: return null
        if (actions.writer.busy || scroll.isScrollInProgress) return null
        for (card in cards) {
            val child = card.layout?.takeIf { it.isAttached } ?: continue
            if (parent.localBoundingBoxOf(child).contains(point)) {
                return Lift(card, point, parent.localPositionOf(child, Offset.Zero), child.size.width)
            }
        }
        return null
    }

    private suspend fun AwaitPointerEventScope.held(down: PointerInputChange): Boolean {
        val released = withTimeoutOrNull(380L) {
            while (true) {
                val finger = awaitPointerEvent(PointerEventPass.Initial).changes.singleOrNull() ?: break
                if (!finger.pressed || (finger.position - down.position).getDistance() > 8.dp.toPx()) break
            }
            true
        }
        return released == null
    }

    private suspend fun AwaitPointerEventScope.carry(drag: Lift): Boolean {
        while (true) {
            val finger = awaitPointerEvent(PointerEventPass.Initial).changes.singleOrNull() ?: return false
            if (finger.isConsumed) return false
            finger.consume()
            drag.pointer = finger.position
            if ((drag.pointer - drag.start).getDistance() > 8.dp.toPx()) drag.moved = true
            if (!finger.pressed) return true
        }
    }

    @Composable
    fun FloatingCard(options: BaseOptions) {
        val drag = lift ?: return
        val density = LocalDensity.current
        LaunchedEffect(drag, density) {
            val edge = with(density) { 46.dp.toPx() }
            val speed = with(density) { 540.dp.toPx() }
            var last = withFrameNanos { it }
            while (true) {
                val now = withFrameNanos { it }
                val elapsed = ((now - last) / 1e9f).coerceAtMost(.05f)
                last = now
                if (!drag.moved) continue
                val x = drag.pointer.x
                val width = scroll.layoutInfo.viewportSize.width
                val direction = ((x - width + edge).coerceAtLeast(0f) - (edge - x).coerceAtLeast(0f)) / edge
                if (abs(direction) > 0) scroll.scrollBy(direction.coerceIn(-1f, 1f) * speed * elapsed)
            }
        }
        val modifier = Modifier.width(with(density) { drag.width.toDp() }).graphicsLayer {
            val position = drag.origin + drag.pointer - drag.start
            translationX = position.x
            translationY = position.y
            rotationZ = if (android.animation.ValueAnimator.areAnimatorsEnabled()) 2f else 0f
            shadowElevation = 14.dp.toPx()
            alpha = .95f
        }.clearAndSetSemantics {}
        CardBody(actions, drag.card.row, options, modifier)
    }
}
