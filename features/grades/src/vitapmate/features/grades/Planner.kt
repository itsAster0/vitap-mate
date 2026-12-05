package vitapmate.features.grades

import androidx.compose.runtime.*
import vitapmate.core.PlanCourse

internal data class PlanRow(val id: Int, val credits: Double = 4.0, val grade: String = "A", val code: String = "", val name: String = "")

@Stable
internal class Planner {
    val rows = mutableStateListOf(PlanRow(1))
    private var nextId by mutableIntStateOf(2)
    var cgpa by mutableStateOf("")
    var completed by mutableStateOf("")
    var target by mutableStateOf<Double?>(null)
    var editBase by mutableStateOf(false)
    var semester by mutableStateOf<List<PlanCourse>>(emptyList())
    var prefilled = false
    var autoLoaded = false

    val untouched get() = rows.size == 1 && rows[0].code.isEmpty() && rows[0] == PlanRow(rows[0].id)

    fun add() {
        rows += PlanRow(nextId++)
    }

    fun loadSemester() {
        if (semester.isEmpty()) return
        rows.clear()
        semester.forEach { rows += PlanRow(nextId++, it.credits, code = it.code, name = it.name) }
    }

    fun update(id: Int, change: (PlanRow) -> PlanRow) {
        val at = rows.indexOfFirst { it.id == id }
        if (at >= 0) rows[at] = change(rows[at])
    }
}
