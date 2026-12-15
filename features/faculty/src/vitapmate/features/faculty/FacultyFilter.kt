package vitapmate.features.faculty

import vitapmate.core.FacultyMember

/** The members of [school] (null: every school) that have every word of [query] in one of their fields. */
internal fun filterFaculty(entries: List<FacultyMember>, query: String, school: String?): List<FacultyMember> {
    val words = query.split(' ', '\t', '\n').filter { it.isNotEmpty() }
    return entries.filter { member ->
        (school == null || member.school == school) && words.all { word -> member.fields().any { it.contains(word, ignoreCase = true) } }
    }
}

private fun FacultyMember.fields() = listOfNotNull(name, school, designation, empId, cabin, email)
