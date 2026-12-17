package vitapmate.ui

/** One span of a [SpanBar] or [SegmentedBar], in the bar's own units; [fill] of it (0 to 1) is solid. */
data class TrackSpan(val from: Float, val to: Float, val tone: Tone, val fill: Float = 1f)
