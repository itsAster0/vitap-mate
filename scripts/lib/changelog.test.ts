import { describe, expect, it } from "bun:test";
import {
  PLAY_CHANGELOG_MAX_CHARS,
  bumpLatestRelease,
  charCount,
  computeNextVersion,
  computeVersionCode,
  formatPlayNotes,
  parseChangelog,
  promoteUnreleased,
  renderChangelog,
  toConvexRegisterPayload,
  toGithubReleaseBody,
  toUpdatesRelease,
  validateVersionName,
} from "./changelog";

const SAMPLE = `# Changelog

Intro line.

## [Unreleased]

### New
- Added release watcher.

### Improved
- Faster refreshes. <!-- since: 3002800 -->

### Fixed

## [3.2.7] - 2026-12-09
<!-- release: code=3002700 priority=3 -->

> 3.2.7 cuts mobile data usage.

### Improved
- Cut mobile data usage by 65–78%+.

### Fixed
- Made Gmail OTP step 6 optional.

### Play
Cut mobile data usage and made Gmail OTP step 6 optional.
`;

describe("changelog parser & renderer", () => {
  it("parses and round-trips unreleased, metadata, since annotations, and Play text", () => {
    const parsed = parseChangelog(SAMPLE);
    expect(parsed.unreleased).toEqual([
      { title: "New", items: [{ text: "Added release watcher." }] },
      { title: "Improved", items: [{ text: "Faster refreshes.", since: 3002800 }] },
    ]);
    expect(parsed.releases).toHaveLength(1);
    const r = parsed.releases[0];
    expect(r.version).toBe("3.2.7");
    expect(r.code).toBe(3002700);
    expect(r.priority).toBe(3);
    expect(r.date).toBe("2026-12-09");
    expect(r.summary).toBe("3.2.7 cuts mobile data usage.");
    expect(r.play).toBe("Cut mobile data usage and made Gmail OTP step 6 optional.");

    const reparsed = parseChangelog(renderChangelog(parsed));
    expect(reparsed).toEqual(parsed);
  });

  it("maps releases cleanly to updates.json, Play notes, GitHub body, and Convex register payload", () => {
    const parsed = parseChangelog(SAMPLE);
    const { doc, entry } = promoteUnreleased(parsed, {
      version: "3.2.8",
      code: 3002800,
      priority: 2,
      date: "2026-12-10",
      summary: "3.2.8 adds release watching.",
    });

    expect(doc.unreleased).toEqual([]);
    expect(doc.releases[0].version).toBe("3.2.8");
    expect(toUpdatesRelease(entry)).toEqual({
      version: "3.2.8",
      code: 3002800,
      summary: "3.2.8 adds release watching.",
      sections: [
        { title: "New", items: ["Added release watcher."] },
        { title: "Improved", items: [{ text: "Faster refreshes.", since: 3002800 }] },
      ],
    });
    expect(formatPlayNotes(entry)).toBe("• Added release watcher.\n• Faster refreshes.\n");
    expect(toGithubReleaseBody(entry)).toContain("## New\n\n- Added release watcher.");
    expect(toGithubReleaseBody(entry)).toContain("Build `3002800`");
    expect(toConvexRegisterPayload(entry, { githubReleaseId: 42, githubReleaseUrl: "https://github.com/a/b/releases/tag/v3.2.8" })).toEqual({
      versionCode: 3002800,
      versionName: "3.2.8",
      track: "production",
      summary: "3.2.8 adds release watching.",
      sections: [
        { title: "New", items: ["Added release watcher."] },
        { title: "Improved", items: ["Faster refreshes."] },
      ],
      githubReleaseId: 42,
      githubReleaseUrl: "https://github.com/a/b/releases/tag/v3.2.8",
    });
  });

  it("enforces the 500-codepoint Google Play changelog cap", () => {
    const parsed = parseChangelog(SAMPLE);
    const longEntry = { ...parsed.releases[0], play: "a".repeat(PLAY_CHANGELOG_MAX_CHARS + 1) };
    expect(charCount("a".repeat(PLAY_CHANGELOG_MAX_CHARS + 1))).toBe(501);
    expect(() => formatPlayNotes(longEntry)).toThrow(/501 chars/);
  });

  it("computes YYMMDDbb versionCode and YY.M.N CalVer without leading zeros", () => {
    expect(computeVersionCode("2026-12-13", [3003001])).toBe(26121301);
    expect(computeVersionCode("2026-12-13", [3003001, 26121301])).toBe(26121302);
    expect(computeVersionCode("2027-01-05", [26121302])).toBe(27010501);
    expect(() => computeVersionCode("2026-12-12", [26121301])).toThrow(/above 26121301/);
    expect(() => computeVersionCode("bad", [])).toThrow(/YYYY-MM-DD/);

    expect(computeNextVersion("2026-12-13", ["3.2.8"])).toBe("26.12.1");
    expect(computeNextVersion("2026-12-13", ["26.12.1", "3.2.8"])).toBe("26.12.2");
    expect(computeNextVersion("2027-01-05", ["26.12.2"])).toBe("27.1.1");

    expect(validateVersionName("26.12.1")).toBe("26.12.1");
    expect(() => validateVersionName("26.01.1")).toThrow(/without leading zeros/);
  });

  it("bumps the latest release build code and folds [Unreleased] bullets", () => {
    const parsed = parseChangelog(SAMPLE);
    const { doc, entry } = bumpLatestRelease(parsed, {
      code: 26121301,
      date: "2026-12-13",
    });
    expect(doc.unreleased).toEqual([]);
    expect(entry.version).toBe("3.2.7");
    expect(entry.code).toBe(26121301);
    expect(entry.play).toBeNull();
    expect(entry.sections.map((s) => s.title)).toEqual(["New", "Improved", "Fixed"]);
  });

  it("rejects empty [Unreleased], duplicate versions, and invalid priority", () => {
    const parsed = parseChangelog(SAMPLE);
    const promoted = promoteUnreleased(parsed, {
      version: "3.2.8",
      code: 3002800,
      priority: 2,
      date: "2026-12-10",
    });
    expect(() =>
      promoteUnreleased(promoted.doc, { version: "3.2.9", code: 3002900, priority: 2, date: "2026-12-11" }),
    ).toThrow(/no bullets/);
    expect(() =>
      promoteUnreleased(parsed, { version: "3.2.7", code: 3002701, priority: 2, date: "2026-12-10" }),
    ).toThrow(/already exists/);
    expect(() =>
      parseChangelog(SAMPLE.replace("priority=3", "priority=6")),
    ).toThrow(/invalid priority/);
  });
});
