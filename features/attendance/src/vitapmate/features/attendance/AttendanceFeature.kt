package vitapmate.features.attendance

import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.UserCheck
import vitapmate.ui.Feature

val attendanceFeature = Feature(
    "attendance",
    "Attendance",
    Lucide.UserCheck,
    detail = { item -> if (item == ATTENDANCE_GUIDE) AttendanceGuide() else CourseDetail(item) },
) { AttendanceScreen() }
