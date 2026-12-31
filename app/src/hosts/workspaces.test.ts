import { describe, expect, it } from "vitest";
import { browseRefusal, parentWithinRoot } from "./workspaces";

describe("browseRefusal", () => {
	it("words each known code", () => {
		for (const code of [
			"no_workspace_root",
			"not_absolute",
			"not_found",
			"outside_workspace_root",
			"not_a_directory",
		]) {
			const text = browseRefusal(code);
			expect(text).not.toBe(code);
			expect(text.length).toBeGreaterThan(10);
		}
	});

	it("reads an Error and trims", () => {
		expect(browseRefusal(new Error(" not_found "))).toBe(browseRefusal("not_found"));
	});

	it("falls back to the raw message", () => {
		expect(browseRefusal("boom")).toBe("boom");
		expect(browseRefusal(new Error("daemon connection closed"))).toBe("daemon connection closed");
	});
});

describe("parentWithinRoot", () => {
	it("walks up verbatim Windows paths, ending at the root's spelling", () => {
		const up = (path: string) => parentWithinRoot("C:\\work", path, "windows");
		expect(up("\\\\?\\C:\\work\\aux\\sub")).toBe("\\\\?\\C:\\work\\aux");
		expect(up("\\\\?\\C:\\work\\aux")).toBe("C:\\work");
		expect(up("\\\\?\\C:\\work")).toBeNull();
		expect(up("\\\\?\\C:\\workspace2\\x")).toBeNull();
		expect(parentWithinRoot("C:\\work", "\\\\?\\C:\\work\\aux")).toBe("C:\\work");
	});

	it("walks up a verbatim UNC path under a plain UNC root", () => {
		const root = "\\\\srv\\share";
		expect(parentWithinRoot(root, "\\\\?\\UNC\\srv\\share\\aux\\sub")).toBe(
			"\\\\?\\UNC\\srv\\share\\aux",
		);
		expect(parentWithinRoot(root, "\\\\?\\UNC\\srv\\share\\aux")).toBe(root);
	});

	it("leaves the prefix alone on a host that is not Windows", () => {
		expect(parentWithinRoot("/work", "/work/\\\\?\\a/b")).toBe("/work/\\\\?\\a");
		expect(parentWithinRoot("C:\\work", "\\\\?\\C:\\work\\a", "linux")).toBeNull();
	});

	it("walks up a POSIX path", () => {
		expect(parentWithinRoot("/work", "/work/a/b")).toBe("/work/a");
		expect(parentWithinRoot("/work", "/work/a")).toBe("/work");
	});

	it("is null at the root and outside it", () => {
		expect(parentWithinRoot("/work", "/work")).toBeNull();
		expect(parentWithinRoot("/work", "/work/")).toBeNull();
		expect(parentWithinRoot("/work", "/other/a")).toBeNull();
		expect(parentWithinRoot("/work", "/workshop/a")).toBeNull();
	});

	it("ignores trailing separators", () => {
		expect(parentWithinRoot("/work/", "/work/a/b/")).toBe("/work/a");
		expect(parentWithinRoot("/work/", "/work/a/")).toBe("/work");
	});

	it("handles Windows-style roots", () => {
		expect(parentWithinRoot("C:\\work", "C:\\work\\a\\b")).toBe("C:\\work\\a");
		expect(parentWithinRoot("C:\\work", "C:\\work\\a")).toBe("C:\\work");
		expect(parentWithinRoot("C:\\work", "C:\\work")).toBeNull();
		expect(parentWithinRoot("C:\\work\\", "C:\\work\\a\\")).toBe("C:\\work");
		expect(parentWithinRoot("C:\\work", "D:\\work\\a")).toBeNull();
	});

	it("ignores case for a Windows daemon and keeps the spelling", () => {
		expect(parentWithinRoot("c:\\work", "C:\\Work\\a\\b", "windows")).toBe("C:\\Work\\a");
		expect(parentWithinRoot("c:\\work", "C:\\Work\\a", "windows")).toBe("C:\\Work");
		expect(parentWithinRoot("C:\\work", "c:/Work/a/b", "windows")).toBe("c:/Work/a");
		expect(parentWithinRoot("C:\\work", "c:\\WORK", "windows")).toBeNull();
		expect(parentWithinRoot("C:\\work", "C:\\workspace2\\a", "windows")).toBeNull();
	});

	it("is case-sensitive for other daemons, else goes by the root's shape", () => {
		expect(parentWithinRoot("/work", "/Work/a", "linux")).toBeNull();
		expect(parentWithinRoot("/work", "/Work/a")).toBeNull();
		expect(parentWithinRoot("C:\\work", "c:\\Work\\a\\b")).toBe("c:\\Work\\a");
		expect(parentWithinRoot("C:\\work", "c:\\work\\a", "linux")).toBeNull();
	});

	it("handles a filesystem root", () => {
		expect(parentWithinRoot("/", "/a")).toBe("/");
		expect(parentWithinRoot("/", "/a/b")).toBe("/a");
		expect(parentWithinRoot("/", "/")).toBeNull();
	});
});
