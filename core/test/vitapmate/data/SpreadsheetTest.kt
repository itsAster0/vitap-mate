package vitapmate.data

import java.io.File
import java.nio.file.Files
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import org.xml.sax.SAXException

class SpreadsheetTest {
    private fun xlsx(entries: Map<String, String>): File {
        val file = Files.createTempFile("spreadsheet-test-", ".xlsx").toFile()
        ZipOutputStream(file.outputStream()).use { zip ->
            for ((name, content) in entries) {
                zip.putNextEntry(ZipEntry(name))
                zip.write(content.encodeToByteArray())
                zip.closeEntry()
            }
        }
        return file
    }

    private fun workbookEntries(sheetXml: String, sharedStringsXml: String? = null): Map<String, String> = buildMap {
        put(
            "xl/workbook.xml",
            """<?xml version="1.0" encoding="UTF-8"?>
            <workbook xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
              <sheets><sheet name="Menu" sheetId="1" r:id="rId1"/></sheets>
            </workbook>""",
        )
        put(
            "xl/_rels/workbook.xml.rels",
            """<?xml version="1.0" encoding="UTF-8"?>
            <Relationships>
              <Relationship Id="rId1" Target="worksheets/sheet1.xml"/>
            </Relationships>""",
        )
        put("xl/worksheets/sheet1.xml", sheetXml)
        if (sharedStringsXml != null) put("xl/sharedStrings.xml", sharedStringsXml)
    }

    @Test
    fun `parses valid workbook rows and shared strings`() {
        val file = xlsx(
            workbookEntries(
                sheetXml = """<?xml version="1.0" encoding="UTF-8"?>
                <worksheet><sheetData>
                  <row r="1">
                    <c r="A1" t="s"><v>0</v></c>
                    <c r="B1" t="inlineStr"><is><t>Idli</t></is></c>
                  </row>
                  <row r="2">
                    <c r="A2"><v>42.0</v></c>
                    <c r="C2" t="b"><v>1</v></c>
                  </row>
                </sheetData></worksheet>""",
                sharedStringsXml = """<?xml version="1.0" encoding="UTF-8"?>
                <sst><si><t>Breakfast</t></si></sst>""",
            ),
        )
        try {
            val tables = readSpreadsheet(file)
            assertEquals(
                mapOf(
                    "Menu" to listOf(
                        listOf("Breakfast", "Idli", ""),
                        listOf("42", "", "TRUE"),
                    ),
                ),
                tables,
            )
        } finally {
            file.delete()
        }
    }

    @Test
    fun `rejects XXE DOCTYPE declarations`() {
        val secret = Files.createTempFile("xxe-secret-", ".txt").toFile().apply { writeText("TOP_SECRET") }
        val file = xlsx(
            workbookEntries(
                sheetXml = """<?xml version="1.0" encoding="UTF-8"?>
                <!DOCTYPE worksheet [<!ENTITY xxe SYSTEM "${secret.toURI()}">]>
                <worksheet><sheetData>
                  <row r="1"><c r="A1" t="inlineStr"><is><t>&xxe;</t></is></c></row>
                </sheetData></worksheet>""",
            ),
        )
        try {
            assertFailsWith<SAXException> { readSpreadsheet(file) }
        } finally {
            file.delete()
            secret.delete()
        }
    }

    @Test
    fun `caps sparse out-of-bounds cell coordinates without OOM`() {
        val file = xlsx(
            workbookEntries(
                sheetXml = """<?xml version="1.0" encoding="UTF-8"?>
                <worksheet><sheetData>
                  <row r="1">
                    <c r="A1" t="inlineStr"><is><t>Safe</t></is></c>
                    <c r="XFD1" t="inlineStr"><is><t>WideBomb</t></is></c>
                    <c r="123" t="inlineStr"><is><t>NoLetters</t></is></c>
                    <c r="AAAAA1" t="inlineStr"><is><t>OverflowRef</t></is></c>
                  </row>
                  <row r="1048576">
                    <c r="XFD1048576" t="inlineStr"><is><t>SparseBomb</t></is></c>
                  </row>
                  <row r="0">
                    <c r="A0" t="inlineStr"><is><t>NegativeRow</t></is></c>
                  </row>
                </sheetData></worksheet>""",
            ),
        )
        try {
            val tables = readSpreadsheet(file)
            assertEquals(mapOf("Menu" to listOf(listOf("Safe"))), tables)
        } finally {
            file.delete()
        }
    }
}
