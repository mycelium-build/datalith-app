@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
package build.mycelium.datalith

import androidx.compose.material3.*
import androidx.compose.runtime.*
import build.mycelium.datalith.core.*
import java.time.LocalDate

internal val priorities = listOf("", "A", "B", "C", "D", "E")
internal fun List<TaskRow>.tags(prefix: String) = flatMap { it.tags.split(" ") }.filter { it.startsWith(prefix) }.distinct().sorted()

@Composable
fun TaskCalendar(date: String, select: (String) -> Unit) {
    val initial = remember { runCatching { LocalDate.parse(date).toEpochDay() * 86400000L }.getOrNull() }
    val state = rememberDatePickerState(initial)
    val choose by rememberUpdatedState(select)
    val picker = remember(state) {
        object : DatePickerState by state {
            override var selectedDateMillis: Long?
                get() = state.selectedDateMillis
                set(day) {
                    state.selectedDateMillis = day
                    if (day != null) choose(LocalDate.ofEpochDay(day / 86400000L).toString())
                }
        }
    }
    DatePicker(picker, title = null, headline = null, showModeToggle = false)
}

@Composable
fun expandedSheet() = rememberBottomSheetState(initialValue = SheetValue.Hidden,
    enabledValues = setOf(SheetValue.Hidden, SheetValue.Expanded))
