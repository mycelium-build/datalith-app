package build.mycelium.datalith

import androidx.compose.foundation.gestures.*
import androidx.compose.animation.core.*
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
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
import build.mycelium.datalith.core.BaseGrouping
import build.mycelium.datalith.core.BaseRowOptions
import kotlin.math.abs
import kotlinx.coroutines.launch

private class BoardCard(val row: BaseRecord, val destinations: Set<Int>, val menu: () -> Unit) {
    var layout: LayoutCoordinates? = null
}

private class Lift(val card: BoardCard, val start: Offset, val origin: Offset, val width: Int, val height: Int) {
    val speed = VelocityTracker()
    var destination by mutableStateOf<Int?>(null)
    val landing get() = destination != null
    var position by mutableStateOf<Offset?>(null)
    val offset get() = position ?: (origin + pointer - start)
    var pointer by mutableStateOf(start)
    var moved by mutableStateOf(false)
}

class BoardDrag(private val scroll: LazyListState) {
    private var slot: LayoutCoordinates? = null
    val movingPath get() = lift?.card?.row?.path
    private val cards = mutableSetOf<BoardCard>()
    private var board: LayoutCoordinates? = null
    private var lift by mutableStateOf<Lift?>(null)
    val target by derivedStateOf {
        val drag = lift?.takeIf { it.moved } ?: return@derivedStateOf null
        drag.destination?.let { return@derivedStateOf it }
        val layout = scroll.layoutInfo
        val x = drag.pointer.x + layout.viewportStartOffset
        layout.visibleItemsInfo.firstOrNull { x >= it.offset && x < it.offset + it.size }
            ?.index?.takeIf { it in drag.card.destinations }
    }

    @Composable
    fun Modifier.draggableCard(row: BaseRecord, destinations: Set<Int>, menu: () -> Unit): Modifier {
        if (destinations.isEmpty()) return this
        val card = remember(this@BoardDrag, row) { BoardCard(row, destinations, menu) }
        DisposableEffect(card) {
            cards.add(card)
            onDispose { cards.remove(card) }
        }
        return onGloballyPositioned { card.layout = it }
            .graphicsLayer { alpha = if (movingPath == row.path) .16f else 1f }
            .semantics { onLongClick("Move card") { menu(); true } }
    }

    @Composable
    fun Modifier.draggableBoard(actions: BaseActions): Modifier {
        val feedback = LocalHapticFeedback.current
        val current by rememberUpdatedState(actions)
        LaunchedEffect(this@BoardDrag) {
            snapshotFlow { target }.collect {
                if (it != null && lift?.landing == false) feedback.performHapticFeedback(HapticFeedbackType.SegmentTick)
            }
        }
        val scope = rememberCoroutineScope()
        return onGloballyPositioned { board = it }.pointerInput(this@BoardDrag) {
            awaitEachGesture {
                val down = awaitFirstDown(false, PointerEventPass.Initial)
                if (current.writer.busy) return@awaitEachGesture
                val drag = hit(down.position) ?: return@awaitEachGesture
                if (!held(down)) return@awaitEachGesture
                val origin = scroll.firstVisibleItemIndex
                feedback.performHapticFeedback(HapticFeedbackType.LongPress)
                slot = null
                lift = drag
                try {
                    val released = carry(drag)
                    val destination = target.takeIf { released }
                    if (released && !drag.moved) drag.card.menu()
                    if (destination != null) {
                        feedback.performHapticFeedback(HapticFeedbackType.GestureEnd)
                        drag.destination = destination
                        scope.launch { land(drag) }
                    }
                    if (destination != null) current.move(drag.card.row, destination) {
                        scope.launch { scroll.animateScrollToItem(origin) }
                    }
                    if (drag.moved) scope.launch { scroll.animateScrollToItem(destination ?: origin) }
                } finally {
                    if (!drag.landing) lift = null
                }
            }
        }
    }

    fun retarget(column: Int) {
        lift?.takeIf { it.landing }?.destination = column
    }

    private suspend fun land(drag: Lift) {
        try {
            val speed = drag.speed.calculateVelocity()
            val flight = Animatable(drag.offset, Offset.VectorConverter)
            if (slotPosition() == null) withFrameNanos { }
            val start = slotPosition() ?: return
            var last = start
            flight.animateTo(start, spring(dampingRatio = .85f, stiffness = 1250f),
                initialVelocity = Offset(speed.x, speed.y)) {
                last = slotPosition() ?: last
                drag.position = value + (last - start)
            }
        } finally {
            if (lift === drag) lift = null
        }
    }

    private fun slotPosition(): Offset? {
        val parent = board?.takeIf { it.isAttached } ?: return null
        val child = slot?.takeIf { it.isAttached } ?: return null
        return parent.localPositionOf(child, Offset.Zero)
    }

    @Composable
    fun slotIndex(rows: List<BaseRecord>, data: BaseData, options: BaseOptions): Int {
        val row = lift?.card?.row ?: return -1
        val existing = rows.indexOfFirst { it.path == row.path }
        if (existing >= 0) return existing
        if (options.sort >= 0) {
            val before = remember(data, row.path, options.sort, options.descending) {
                val order = BaseRowOptions("", emptyMap(), options.sort.toUInt(), options.descending, BaseGrouping.Ungrouped)
                data.request.sections(order).flatMap { it.indices }.asSequence()
                    .map { data.rows[it.toInt()].path }.takeWhile { it != row.path }.toSet()
            }
            return rows.count { it.path in before }
        }
        val index = rows.indexOfFirst { it.path.compareTo(row.path, ignoreCase = true) > 0 }
        return if (index < 0) rows.size else index
    }

    fun Modifier.landingSlot() = onGloballyPositioned { slot = it }

    @Composable
    fun Slot(modifier: Modifier) {
        val height = lift?.height ?: return
        Spacer(modifier.fillMaxWidth().height(with(LocalDensity.current) { height.toDp() })
            .landingSlot())
    }

    private fun hit(point: Offset): Lift? {
        val parent = board ?: return null
        if (scroll.isScrollInProgress) return null
        for (card in cards) {
            val child = card.layout?.takeIf { it.isAttached } ?: continue
            if (parent.localBoundingBoxOf(child).contains(point)) {
                return Lift(card, point, parent.localPositionOf(child, Offset.Zero), child.size.width, child.size.height)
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
            drag.speed.addPosition(finger.uptimeMillis, finger.position)
            drag.pointer = finger.position
            if ((drag.pointer - drag.start).getDistance() > 8.dp.toPx()) drag.moved = true
            if (!finger.pressed) return true
        }
    }

    @Composable
    fun FloatingCard(actions: BaseActions, options: BaseOptions) {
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
                if (drag.landing) break
                if (!drag.moved) continue
                val x = drag.pointer.x
                val width = scroll.layoutInfo.viewportSize.width
                val direction = ((x - width + edge).coerceAtLeast(0f) - (edge - x).coerceAtLeast(0f)) / edge
                if (abs(direction) > 0) scroll.scrollBy(direction.coerceIn(-1f, 1f) * speed * elapsed)
            }
        }
        val modifier = Modifier.width(with(density) { drag.width.toDp() }).graphicsLayer {
            val position = drag.offset
            translationX = position.x
            translationY = position.y
            rotationZ = if (!drag.landing && android.animation.ValueAnimator.areAnimatorsEnabled()) 2f else 0f
            shadowElevation = 14.dp.toPx()
            alpha = .95f
        }.clearAndSetSemantics {}
        CardBody(actions, drag.card.row, options, modifier)
    }
}
