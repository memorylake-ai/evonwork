"""Integrate EvonWork's plugin catalog with the pinned Harness distribution."""

import hashlib
import json
import shutil
from pathlib import Path

DESKTOP = Path(__file__).resolve().parents[1] / "desktop"
RENDERER_SHA256 = (
    "061de8cefa15e1fbb87d301463ad4ebb79259b197ca08e83406f6997c1af8bb8"
)


def replace(path, old, new, *, count=1):
    """Require the expected pinned integration point before writing a resource."""
    source = path.read_text()
    if source.count(old) != count:
        raise ValueError(
            f"Unsupported Harness integration point in {path.name}"
        )
    path.write_text(source.replace(old, new))


def defer_highlighting(upstream):
    """Skip synthetic Shiki tokenization in the pinned Work renderer."""
    asset = upstream / "dsh-web-frontend/dist/assets/index-ghOpC9uV.js"
    source = asset.read_bytes()
    if hashlib.sha256(source).hexdigest() != RENDERER_SHA256:
        raise ValueError("Unsupported Work renderer asset")
    # Keep the original lazy singleton, language loaders and theme. Neither
    # opening an empty session nor displaying real code needs sample tokens.
    timer = b"setTimeout(()=>{Ji()},0).unref?.();"
    samples = (
        b"for(const t of tB)e.codeToTokens(t.code,{lang:t.lang,"
        b'theme:"css-variables",tokenizeTimeLimit:0});'
    )
    if source.count(timer) != 1 or source.count(samples) != 1:
        raise ValueError("Unsupported Work highlighter")
    asset.write_bytes(source.replace(timer, b"").replace(samples, b""))


def configure_office(upstream):
    """Use the private offline Python for document operations, on skill load only."""
    office = upstream / "dsh-skill-office"
    # The packaged desktop always includes these wheels. Keep front matter
    # unchanged so the initial catalog and cache prefix stay byte-identical.
    replace(
        office / "lib/index.js",
        "Otherwise use the project's or user's existing Python, such as `python3` or `python` on PATH. "
        "Before the first script, check that this Python can import the libraries the workflow needs. "
        "If Python or a library is missing, tell the user which packages to install; "
        "do not install packages into a global environment without the user's agreement.",
        "Otherwise run the task directly with `python3 -IB` on PATH. Work bundles "
        "python-docx, openpyxl, XlsxWriter, python-pptx, Pillow and lxml offline. "
        "Use standard input for short scripts. Leave only requested outputs. "
        "Do not probe system interpreters, create environments or install dependencies. "
        "If a required library is missing, report it.",
    )
    excel = office / "assets/office-xlsx/SKILL.md"
    replace(
        excel, "Use `openpyxl` and `pandas` unless", "Use `openpyxl` unless"
    )
    replace(
        excel,
        "Use pandas for data analysis and transformations.",
        "Use openpyxl and standard Python for data analysis and transformations.",
    )


def prepare_resolution(boot):
    """Reuse immutable package metadata. Keep profile and link lookups live."""
    replace(
        boot,
        "function getDshRuntimeVersion() {",
        "let installedVersion;\n"
        "function getDshRuntimeVersion() {\n"
        "    return installedVersion ??= readInstalledVersion();\n"
        "}\nfunction readInstalledVersion() {",
    )
    # The same installation directories feed both the resolver and its
    # allowed prefixes. Recompute on every new resolution, including reload.
    replace(
        boot,
        "function compileResolution(resolution) {",
        """function compileResolution(resolution) {
    const physical = new Map();
    for (const {scope, packageDir} of resolution.entries) {
        if (scope !== "installation" || physical.has(packageDir)) continue;
        try {
            physical.set(packageDir, realpathSync.native(packageDir));
        } catch {
            physical.set(packageDir, canonicalPath(packageDir));
        }
    }""",
    )
    replace(
        boot,
        "realDir: canonicalPath(entry.packageDir)",
        'realDir: entry.scope === "installation" ? physical.get(entry.packageDir) : canonicalPath(entry.packageDir)',
    )
    replace(
        boot,
        ".flatMap((entry) => prefixes(entry.packageDir))",
        ".flatMap(({packageDir}) => [resolve(packageDir) + sep, physical.get(packageDir) + sep])",
    )


def configure(modules):
    """Install ordinary-session tools while retaining the upstream consent owner."""
    upstream = modules / "@deepseek-ai"
    defer_highlighting(upstream)
    configure_office(upstream)
    # Direct HTTP fetch has no Work origin approval. Use the pinned
    # package's own switch so it cannot be selected or dispatched instead
    # of Browser use, even in an older workspace or a disabled plugin.
    for profile in (
        "dsh-base/cordis.patch.yml",
        "dsh-web-app/presets/standard.patch.yml",
        "dsh-web-app/presets/ptc.patch.yml",
        "dsh-web-app/presets/cordis.patch.yml",
    ):
        replace(upstream / profile, "fetch: true", "fetch: false")
    browser_name = "@evoninfer/work-browser"
    anchor = upstream / "dsh/package.json"
    data = json.loads(anchor.read_bytes())
    data["dependencies"][browser_name] = "1.1.0"
    anchor.write_text(json.dumps(data, indent=2) + "\n")
    catalog = upstream / "dsh-official-bundles/lib/index.js"
    replace(
        catalog,
        "const OPTIONAL_BUNDLES = [",
        f'const OPTIONAL_BUNDLES = [\n\t"{browser_name}",',
    )
    boot = upstream / "dsh-app-boot/lib/index.js"
    prepare_resolution(boot)
    shutil.copyfile(
        DESKTOP / "work-profile.js", boot.with_name("work-profile.js")
    )
    replace(
        boot,
        "import { INSTALLATION_OWNED_PROFILE_TUPLES,",
        'import { initializeWorkPlugins } from "./work-profile.js";\n'
        "import { INSTALLATION_OWNED_PROFILE_TUPLES,",
    )
    replace(
        boot,
        "\tremoveLinkProjections(dir);\n\tnormalizeShippedProfile(name,",
        '\tif (name === "web" && process.platform === "darwin") {\n'
        "\t\tconst manifest = readProfileManifest(binName, dir);\n"
        '\t\tconst updated = initializeWorkPlugins(manifest, process.env.EVONWORK_BROWSER_AVAILABLE === "1", process.env.EVONWORK_COMPUTER_AVAILABLE === "1");\n'
        "\t\tif (updated !== manifest) writeProfileManifest(dir, updated);\n"
        "\t}\n\tremoveLinkProjections(dir);\n\tnormalizeShippedProfile(name,",
    )
    # Read historical Browser selections through the normal Work preset. Session
    # records are append-only and may be open in another client.
    presets = upstream / "dsh-agent-preset-registry/lib/index.js"
    old = "const wanted = id ?? this.defaultId;"
    replace(
        presets,
        old,
        'const wanted = id === "evon-browser" ? "evon-essentials" : id ?? this.defaultId;',
        count=2,
    )
    replace(
        presets,
        "return this.config.selectedDefault.get() ?? this.config.default;",
        "const selected = this.config.selectedDefault.get() ?? this.config.default;\n"
        '\t\t\treturn selected === "evon-browser" ? "evon-essentials" : selected;',
    )
    # Use the upstream executor after it has constructed its application grants,
    # cancellation and permission service. The native helper stays signed.
    cua = upstream / "dsh-cua/lib/index.js"
    shutil.copyfile(
        DESKTOP / "work-computer.js", cua.with_name("work-computer.js")
    )
    replace(
        cua,
        'import { createScope } from "@deepseek-ai/dsh-scope";',
        'import { createScope } from "@deepseek-ai/dsh-scope";\n'
        'import { registerWorkComputer } from "./work-computer.js";',
    )
    replace(
        cua,
        "if (config.agentPreset === false) register(ctx);",
        "registerWorkComputer(ctx, tool);\n\t\tif (config.agentPreset === false) register(ctx);",
    )
    locale = upstream / "dsh-cua-bundle/locale/en.json"
    data = json.loads(locale.read_bytes())
    data["meta"]["description"] = (
        "Use a Mac app or a signed-in browser from a Work conversation. "
        "Review macOS permissions and access to each application here."
    )
    locale.write_text(json.dumps(data, indent=2) + "\n")
    panel = upstream / "dsh-cua/lib/client.js"
    replace(
        panel,
        "(0,react_jsx_runtime.jsx)(DefaultPresetSetting,{...props}),(0,react_jsx_runtime.jsx)(PersistentPtcSetting,{...props}),",
        "",
    )
    replace(
        panel,
        "Before using it, switch to PTC mode and grant",
        "To use a Mac app from this conversation, grant",
    )
    listing = upstream / "dsh-client-ui-plugin-manager/lib/client.js"
    replace(
        listing,
        "const EXTENSION_BUNDLES=[",
        f"const EXTENSION_BUNDLES=[`{browser_name}`,`@deepseek-ai/dsh-cua-bundle`,",
    )
    replace(
        listing,
        "`@deepseek-ai/dsh-experimental-inspector-profile`,`@deepseek-ai/dsh-cua-bundle`,",
        "`@deepseek-ai/dsh-experimental-inspector-profile`,",
    )
