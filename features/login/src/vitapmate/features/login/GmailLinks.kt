package vitapmate.features.login

internal enum class GmailPage(val fragment: String) {
    Forwarding("settings/fwdandpop"),
    Filters("settings/filters"),
}

internal const val CHROME = "com.android.chrome"

/** The Gmail app: it has no forwarding or filter settings, so links never go to it. */
private const val GMAIL_APP = "com.google.android.gm"

/** What Android answers for "the default browser" when there is none: its app chooser. */
private const val CHOOSER = "android"

private const val HEX = "0123456789ABCDEF"

private fun encodeUrlComponent(s: String): String {
    val bytes = s.encodeToByteArray()
    val out = StringBuilder(bytes.size * 2)
    for (b in bytes) {
        val c = b.toInt() and 0xFF
        val unreserved = (c in 'a'.code..'z'.code) ||
            (c in 'A'.code..'Z'.code) ||
            (c in '0'.code..'9'.code) ||
            c == '-'.code || c == '_'.code || c == '.'.code || c == '*'.code
        when {
            unreserved -> out.append(c.toChar())
            c == ' '.code -> out.append('+')
            else -> {
                out.append('%')
                out.append(HEX[c ushr 4])
                out.append(HEX[c and 0x0F])
            }
        }
    }
    return out.toString()
}

private fun gmailBase(account: String?): String =
    if (account.isNullOrBlank()) "https://mail.google.com/mail/u/0/"
    else "https://mail.google.com/mail/?authuser=${encodeUrlComponent(account)}"

internal fun gmailUrl(page: GmailPage, account: String?): String =
    "${gmailBase(account)}#${page.fragment}"

/**
 * [page] in the college Gmail: under [collegeMail] when known, else through Google's account
 * chooser, since `/u/0/` is usually the personal Gmail that was the wrong one.
 */
internal fun collegeGmailUrl(page: GmailPage, collegeMail: String?): String =
    if (!collegeMail.isNullOrBlank()) gmailUrl(page, collegeMail)
    else "https://accounts.google.com/AccountChooser?service=mail&continue=${encodeUrlComponent("https://mail.google.com/mail/#${page.fragment}")}"

/**
 * Browsers to try after Chrome for Gmail's web pages, given Android's [default] for an https link
 * and every app that [handles] one: the default first, then other browsers, never Chrome (already
 * tried), the chooser, or the Gmail app.
 */
internal fun browsersFor(default: String?, handles: List<String>): List<String> =
    (listOfNotNull(default) + handles).filter { it != CHROME && it != CHOOSER && it != GMAIL_APP }.distinct()
