package vitapmate.features.faculty

import vitapmate.core.FacultyMember
import vitapmate.ui.mergeRanges
import vitapmate.ui.searchTokens
import vitapmate.ui.shiftedBy

/**
 * The searched fields, best first. A code is looked up by any part of it and never by a near miss,
 * which would be another room or person. The list doesn't show [isShown] = false ones unless matched.
 */
internal enum class FacultyField(val isCode: Boolean = false, val isShown: Boolean = true) {
    Name,
    School,
    Designation,
    Cabin(isCode = true),
    EmpId(isCode = true, isShown = false),
    Email(isCode = true, isShown = false),
    ;

    fun of(member: FacultyMember): String? = when (this) {
        Name -> member.name
        School -> member.school
        Designation -> member.designation
        Cabin -> member.cabin
        EmpId -> member.empId
        Email -> member.email
    }
}

/** A member the search found, with the parts of their fields that it matched. */
internal data class FacultyMatch(val member: FacultyMember, private val marks: Map<FacultyField, List<IntRange>> = emptyMap()) {
    fun marksIn(field: FacultyField): List<IntRange> = marks[field].orEmpty()

    /** "Professor · SCOPE" and what matched in it. */
    val about: Pair<String, List<IntRange>> get() = joined(listOf(FacultyField.Designation, FacultyField.School))

    /** The matched fields that the list doesn't show otherwise, and what matched in them. Empty if none. */
    val hidden: Pair<String, List<IntRange>>
        get() = joined(FacultyField.entries.filter { !it.isShown && marksIn(it).isNotEmpty() })

    private fun joined(fields: List<FacultyField>): Pair<String, List<IntRange>> {
        val line = StringBuilder()
        val ranges = fields.flatMap { field ->
            val text = field.of(member).orEmpty()
            if (text.isBlank()) return@flatMap emptyList()
            if (line.isNotEmpty()) line.append(" · ")
            marksIn(field).shiftedBy(line.length).also { line.append(text) }
        }
        return line.toString() to ranges
    }
}

/** The members of a directory, ready to be searched on every keystroke. */
internal class FacultyIndex(members: List<FacultyMember>) {
    private val entries = members.map { member ->
        member to FacultyField.entries.mapNotNull { field -> field.of(member)?.let { SearchText(field, it) } }
    }

    /**
     * The members of [school] (null: every school) that match every word of [query], best first and
     * otherwise in the directory's order. Words match in any order and any field, and may be
     * shortened, be initials or have a typo.
     */
    fun search(query: String, school: String?): List<FacultyMatch> {
        val readings = readings(query)
        return entries.filter { (member, _) -> school == null || member.school == school }
            .mapNotNull { (member, texts) ->
                readings.mapNotNull { match(texts, it) }.minWithOrNull(BEST_FIRST)?.let { member to it }
            }
            .sortedWith(compareBy(BEST_FIRST) { it.second })
            .map { (member, found) ->
                FacultyMatch(member, found.hits.groupBy({ it.text.field }, { it.text.marks(it.spans) }).mapValues { it.value.flatten().mergeRanges() })
            }
    }
}

/** How well a word of the search matched, best first. */
private enum class Quality { NameWord, NameStart, NamePart, OtherField, Initials, Typo, Loose }

/** Titles the directory has for some members only. */
private val TITLES = setOf("dr", "prof", "professor", "mr", "mrs", "ms", "shri", "smt")

/**
 * A word of the search, in lowercase letters and digits.
 * [joined]: made of several ("p.k."), so a near miss of it means nothing.
 * [typing]: the last word, which may have just been started.
 */
private data class Token(
    val text: String,
    val joined: Boolean = false,
    val isEmail: Boolean = false,
    val typing: Boolean = false,
    val optional: Boolean = false,
)

/** The ways to read [query]: "p.k. babu" is "pk babu", "p k babu" or "pkbabu". */
private fun readings(query: String): List<List<Token>> {
    val written = searchTokens(query).map { word ->
        Token(word.letters(), joined = word.parts().size > 1, isEmail = '@' in word) to word.parts().map(::Token)
    }
    return buildList {
        add(written.map { it.first })
        add(written.flatMap { (token, parts) -> if (token.isEmail) listOf(token) else parts })
        if (written.size > 1 && written.none { it.first.isEmail }) add(listOf(Token(query.letters(), joined = true)))
    }.map { it.inMatchingOrder(stillTyping = query.lastOrNull()?.isLetterOrDigit() == true) }.distinct()
}

/** Longest first, so that in "b babu" the "b" is left with the other name. Titles last: they can be missing. */
private fun List<Token>.inMatchingOrder(stillTyping: Boolean): List<Token> {
    val words = filter { it.text.isNotEmpty() }
    val hasName = words.any { it.text !in TITLES }
    return words
        .mapIndexed { i, token -> token.copy(typing = stillTyping && i > 0 && i == words.lastIndex, optional = hasName && token.text in TITLES) }
        .distinctBy { it.text }
        .sortedWith(compareBy({ it.optional }, { -it.text.length }))
}

private fun String.letters() = filter(Char::isLetterOrDigit).map(Char::lowercaseChar).joinToString("")

private fun String.parts() = searchTokens(map { if (it.isLetterOrDigit()) it.lowercaseChar() else ' ' }.joinToString(""))

/** Where a word of the search is in [text]: [spans] of its letters. */
private class Hit(val text: SearchText, val quality: Quality, val spans: List<IntRange>)

private class Found(val worst: Quality, val sum: Int, val hits: List<Hit>)

private val BEST_FIRST = compareBy<Found>({ it.worst }, { it.sum })

private fun match(texts: List<SearchText>, tokens: List<Token>): Found? {
    val taken = mutableMapOf<FacultyField, List<IntRange>>()
    val hits = mutableListOf<Hit>()
    var worst = Quality.NameWord
    var sum = 0
    for (token in tokens) {
        val searched = if (token.isEmail) texts.filter { it.field == FacultyField.Email } else texts
        fun look(find: SearchText.(Token, List<IntRange>) -> Hit?) = searched.mapNotNull { it.find(token, taken[it.field].orEmpty()) }
        val direct = look(SearchText::direct)
        val best = (direct.ifEmpty { look(SearchText::initials) }.ifEmpty { look(SearchText::nearMiss) }).minByOrNull { it.quality }
        if (best == null) {
            if (!token.optional) return null
            sum += Quality.entries.size
            continue
        }
        if (!token.optional) worst = maxOf(worst, best.quality)
        sum += best.quality.ordinal
        taken[best.text.field] = taken[best.text.field].orEmpty() + best.spans
        hits += best
        // "as" is marked in "Associate" too when it found "Asha", but a hidden email stays hidden.
        hits += direct.filter { it !== best && it.text.field.isShown }
    }
    return Found(worst, sum, hits)
}

/** [source] as its lowercase letters and digits, which remember where they were. */
private class SearchText(val field: FacultyField, private val source: String) {
    private val at = source.indices.filter { source[it].isLetterOrDigit() }
    private val letters = source.letters()

    /** Spans of [letters] without anything in between in [source]. */
    private val words = buildList {
        var start = 0
        for (i in at.indices) {
            if (i == at.lastIndex || at[i + 1] != at[i] + 1) {
                add(start..i)
                start = i + 1
            }
        }
    }

    /** The words a name is made of. Only a whole title in the search matches a title. */
    private val ownWords = if (field == FacultyField.Name) words.filter { letters.substring(it) !in TITLES } else words

    private fun IntRange.isFree(taken: List<IntRange>) = taken.none { it.first <= last && first <= it.last }

    /** [token] as it's written: from the start of a word, maybe on into the next ones, or else inside a word. */
    fun direct(token: Token, taken: List<IntRange>): Hit? {
        val text = token.text
        val starts = words.mapNotNull { word ->
            val span = word.first..<word.first + text.length
            if (!letters.startsWith(text, word.first) || !span.isFree(taken)) return@mapNotNull null
            val whole = words.any { it.last == span.last }
            val title = word !in ownWords && span.last <= word.last
            val quality = when {
                title && !whole -> return@mapNotNull null
                title -> Quality.OtherField
                field == FacultyField.Name -> if (whole) Quality.NameWord else Quality.NameStart
                // A lone "p" is an initial, not every professor.
                text.length > 1 || whole || text[0].isDigit() || token.typing -> Quality.OtherField
                else -> return@mapNotNull null
            }
            Hit(this, quality, listOf(span))
        }
        return starts.minByOrNull { it.quality } ?: inside(token, taken)
    }

    private fun inside(token: Token, taken: List<IntRange>): Hit? {
        if (token.text.length < 3 || token.joined && !field.isCode) return null
        return (if (field.isCode) listOf(letters.indices) else ownWords).firstNotNullOfOrNull { word ->
            val start = letters.indexOf(token.text, word.first)
            (start..<start + token.text.length)
                .takeIf { start >= 0 && it.last <= word.last && it.isFree(taken) }
                ?.let { Hit(this, if (field == FacultyField.Name) Quality.NamePart else Quality.OtherField, listOf(it)) }
        }
    }

    /** [token] as the first letters of the name's words, in their order. */
    fun initials(token: Token, taken: List<IntRange>): Hit? {
        if (field != FacultyField.Name || token.joined || token.text.length !in 2..4) return null
        val firsts = mutableListOf<IntRange>()
        for (word in ownWords) {
            if (firsts.size < token.text.length && letters[word.first] == token.text[firsts.size] && word.isFree(taken)) firsts += word.first..word.first
        }
        return if (firsts.size == token.text.length) Hit(this, Quality.Initials, firsts) else null
    }

    /** [token] as a misspelled word. Codes have none. */
    fun nearMiss(token: Token, taken: List<IntRange>): Hit? {
        if (field.isCode || token.joined || token.text.any(Char::isDigit)) return null
        return ownWords.filter { it.isFree(taken) }.mapNotNull { span ->
            val word = letters.substring(span)
            val typo = findTypo(token.text, word, anyLetter = field == FacultyField.Name)
            if (typo != null) {
                val quality = if (typo.edits == 1) Quality.Typo else Quality.Loose
                return@mapNotNull Hit(this, quality, listOf(span.first..<span.first + typo.length))
            }
            val scattered = if (field == FacultyField.Name) scatteredLetters(token.text, word) else null
            scattered?.let { found -> Hit(this, Quality.Loose, found.map { span.first + it..span.first + it }) }
        }.minByOrNull { it.quality }
    }

    /** Where [spans] are in [source]. "CB-214" is marked as one, and words with a space in between apart. */
    fun marks(spans: List<IntRange>): List<IntRange> = spans.flatMap { span ->
        span.map { i ->
            val gap = if (i > span.first) at[i - 1] + 1..<at[i] else IntRange.EMPTY
            if (gap.none { source[it].isWhitespace() }) at[i] - gap.count()..at[i] else at[i]..at[i]
        }
    }
}

/** [edits] turn what was typed into the first [length] letters of a word. */
internal data class WordTypo(val edits: Int, val length: Int)

/**
 * [typed] as a misspelling of [word]: a missing, extra or wrong letter, or two swapped ones.
 * Up to six letters allow one edit and longer words two. A wrong letter counts as two edits in a
 * word of three or four letters, where it makes another name (Ravi, Rani), and if not [anyLetter].
 * With five letters or more, [word] may still be unfinished.
 */
internal fun findTypo(typed: String, word: String, anyLetter: Boolean = true): WordTypo? {
    if (typed.length < 3 || word.length < 3) return null
    // Names that differ in their first letter only (Ramesh, Suresh) are other names.
    if (typed[0] != word[0] && typed[0] != word[1] && typed[1] != word[0]) return null
    val allowed = if (typed.length < 7) 1 else 2
    val wrongLetter = if (anyLetter && typed.length >= 5) 1 else 2
    var beforeLast = IntArray(0)
    var last = IntArray(word.length + 1) { it }
    for (i in 1..typed.length) {
        val row = IntArray(word.length + 1)
        row[0] = i
        for (j in 1..word.length) {
            val same = typed[i - 1] == word[j - 1]
            row[j] = minOf(last[j] + 1, row[j - 1] + 1, last[j - 1] + if (same) 0 else wrongLetter)
            if (i > 1 && j > 1 && typed[i - 1] == word[j - 2] && typed[i - 2] == word[j - 1]) row[j] = minOf(row[j], beforeLast[j - 2] + 1)
        }
        beforeLast = last
        last = row
    }
    return (3..word.length)
        .filter { length -> last[length] <= if (length == word.length) allowed else if (typed.length >= 5) 1 else 0 }
        .map { WordTypo(last[it], it) }
        .minWithOrNull(compareBy({ it.edits }, { -it.length }))
}

/** Where the letters of [typed] are in [word], in order, when they are most of it ("srnvs" in "srinivas"). */
internal fun scatteredLetters(typed: String, word: String): List<Int>? {
    if (typed.length < 5 || typed[0] != word[0] || typed.length * 5 < word.length * 3) return null
    val found = mutableListOf<Int>()
    for (i in word.indices) if (found.size < typed.length && word[i] == typed[found.size]) found += i
    return found.takeIf { it.size == typed.length }
}
