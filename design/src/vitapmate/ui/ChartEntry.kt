package vitapmate.ui

/** One value of a [LineChart], [BarChart] or [StackedBar]; a line is all one colour and ignores [tone]. */
data class ChartEntry(val label: String, val value: Double, val tone: Tone? = null)
