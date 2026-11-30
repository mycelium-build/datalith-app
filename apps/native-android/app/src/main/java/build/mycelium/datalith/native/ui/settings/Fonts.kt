package build.mycelium.datalith.native.ui.settings

import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import build.mycelium.datalith.native.data.*
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.workspace.Workspace

@Composable
internal fun FontsPage(vm: Workspace) {
    val a = LocalAppearance.current
    val initial = a.isDark()
    var dark by rememberSaveable { mutableStateOf(initial) }
    var picking by rememberSaveable { mutableStateOf<FontRole?>(null) }
    val v = a.slot(dark)
    SettingsScroll {
        Segments(listOf(a.slot(false).name, a.slot(true).name), if (dark) 1 else 0) {
            dark = it == 1
        }
        Group {
            for (role in FontRole.entries) {
                if (role != FontRole.Interface) DividerLine()
                val choice = a.font(v, role)
                val label =
                    if (choice == Family.Default) "Default · ${choice.effective(role).label}"
                    else choice.label
                SettingRow(role.name, label, valueFont = choice.resolve(role)) { picking = role }
            }
        }
        Group { SettingRow("Apply to all variants") { vm.changeSettings { applyFontsToAll(v) } } }
    }
    picking?.let { role ->
        PickerSheet(role.name, { picking = null }) {
            for (f in Family.entries) Choice(f.label, a.font(v, role) == f, f.resolve(role)) {
                vm.changeSettings { font(v, role, f) }
                picking = null
            }
        }
    }
}
