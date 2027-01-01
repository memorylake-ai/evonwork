"""Adapt the pinned Harness frontend for EvonWork's local workspace."""

import re

# The standalone profile emits its build-time titles and locale dictionaries as
# separate Cordis modules. Only these five first-party UI modules contain product
# copy. Other modules, user documents, API data and provider names stay intact.
MODULE = re.compile(
    rb"window\.__ModuleLoader__\.load\(\{id:[`\x22]([@/a-zA-Z0-9_.-]+)[`\x22]"
)
PRODUCT_MODULES = {
    b"@deepseek-ai/dsh-client-ui-layout",
    b"@deepseek-ai/dsh-client-ui-settings-models",
    b"@deepseek-ai/dsh-client-ui-settings-account",
    b"@deepseek-ai/dsh-client-ui-plugin-manager",
    b"@deepseek-ai/dsh-client-ui-sidebar-documentpreview",
}
CONNECTION_MODULE = b"@deepseek-ai/dsh-client-connection"
DELIVERABLES = b"@deepseek-ai/dsh-client-ui-deliverables"
DOCUMENT = b"@deepseek-ai/dsh-client-ui-sidebar-documentpreview"


def artifact_views(name, module):
    """Wire only pinned Harness components to the authenticated file reader."""
    if b"window.EvonArtifacts" in module:
        return module
    if name == DOCUMENT:
        anchor = b"if(!interactivePreview)return(0,react_jsx_runtime.jsx)(BasicHtmlFrame,"
        return module.replace(
            anchor,
            b"if(window.EvonArtifacts)return react.createElement("
            b"window.EvonArtifacts.Document,{react,data:content.data,name:frameName},resourceAddress);"
            + anchor,
            1,
        )
    anchor = b"inject:()=>({hooks:{changesDiff:diffs.state,presentedOpen:opener.state,"
    tail = (
        b"function DeliverablesTail(props){const matched=selectDeliverables(props);"
        b"return matched===null?null:(0,react_jsx_runtime.jsx)(Deliverables,{...props,matched})}"
    )
    module = module.replace(
        b"`remote.session`,`sidebarRightTabs`",
        b"`remote.session`,`remote.workspaceFiles`,`sidebarRightTabs`",
        1,
    )
    if anchor not in module or tail not in module:
        return module
    return module.replace(
        anchor,
        anchor.replace(
            b"hooks:", b"artifactFiles:ctx.remote.workspaceFiles,hooks:"
        ),
        1,
    ).replace(
        tail,
        b"function DeliverablesTail(props){const matched=selectDeliverables(props);"
        b"const tail=matched===null?null:(0,react_jsx_runtime.jsx)(Deliverables,{...props,matched});"
        b"if(!window.EvonArtifacts)return tail;"
        b"const paths=[...(selectProducedFiles(props)??[]),...presentedForClosing(props).map(f=>f.path)];"
        b"return react.createElement(react.Fragment,null,react.createElement("
        b"window.EvonArtifacts.Gallery,{...props,react,paths},props.sessionId),tail)}",
        1,
    )


NETWORK_WATCH = b"function watchBrowserNetwork(controller){"
LOCAL_NETWORK_WATCH = NETWORK_WATCH + (
    b'if(["localhost","127.0.0.1","[::1]"].includes(globalThis.location?.hostname)){'
    b"controller.setNetworkAvailable(true);return()=>{}}"
)
PREVIEW = re.compile(
    rb"welcomeBody:`DeepSeek Harness 0\.2 is still in preview,[^`]*`"
)
NOTICE = (
    b"welcomeBody:`EvonBot works with the files in your selected workspace. "
    b"Review tool approvals before proceeding. This version uses a preview "
    b"agent runtime. Your conversations are saved on this computer.`"
)
ICON = re.compile(
    r'<link\b[^>]*href="\./(?:apple-touch-icon\.png|favicon(?:-dark)?\.svg)"[^>]*>',
    re.IGNORECASE,
)


def page(source):
    """Brand the initial document before the renderer selects a session title."""
    source = re.sub(
        r"<title>[^<]*</title>", "<title>EvonBot</title>", source, count=1
    )
    return ICON.sub("", source).replace(
        "</head>",
        '<link rel="icon" href="/_evoninfer/brand.png" type="image/png">'
        '<link rel="stylesheet" href="/_evoninfer/harness-theme.css">'
        '<link rel="stylesheet" href="/_evoninfer/work-memory.css">'
        '<script defer src="/_evoninfer/work-memory.js"></script>'
        '<script src="/_evoninfer/preview-source.js"></script>'
        '<script src="/_evoninfer/work-artifacts.js"></script>'
        '<script defer src="/_evoninfer/harness-theme.js"></script></head>',
        1,
    )


def modules(source):
    """Adapt local connectivity, product copy and layout in the pinned UI."""
    if (
        b"DeepSeek Harness" not in source
        and b"wsPlusRef" not in source
        and b"dsh.conversation.contentWidth" not in source
        and CONNECTION_MODULE not in source
        and DELIVERABLES not in source
        and DOCUMENT not in source
    ):
        return source
    parts = []
    offset = 0
    # Let the regex engine skip directly to the literal prefix in multi-MB
    # bundles. Keep the original line boundary for trusted module headers.
    matches = [
        m
        for m in MODULE.finditer(source)
        if not m.start() or source[m.start() - 1 : m.start()] == b"\n"
    ]
    for index, match in enumerate(matches):
        conversation = match[1] == b"@deepseek-ai/dsh-client-ui-conversation"
        connection = match[1] == CONNECTION_MODULE
        workspace = match[1] == b"@deepseek-ai/dsh-client-ui-workspace"
        if not (
            workspace
            or conversation
            or connection
            or match[1] == DELIVERABLES
            or match[1] in PRODUCT_MODULES
        ):
            continue
        end = (
            matches[index + 1].start()
            if index + 1 < len(matches)
            else len(source)
        )
        module = source[match.start() : end]
        if match[1] in (DELIVERABLES, DOCUMENT):
            updated = artifact_views(match[1], module)
            if updated != module:
                parts.append(source[offset : match.start()])
                offset = end
                parts.append(updated.replace(b"DeepSeek Harness", b"EvonBot"))
                continue
        if workspace:
            # Reuse the native workspace flow. The page never supplies a path.
            updated = module.replace(
                b"{ref:wsPlusRef,type:",
                b'{"data-evon-add-folder":true,ref:wsPlusRef,type:',
                1,
            )
            if updated != module:
                parts.extend((source[offset : match.start()], updated))
                offset = end
            continue
        if connection:
            # A disconnected network interface still has a working loopback.
            # The Harness transport monitors its own socket and retries it.
            if NETWORK_WATCH in module and LOCAL_NETWORK_WATCH not in module:
                parts.extend(
                    (
                        source[offset : match.start()],
                        module.replace(NETWORK_WATCH, LOCAL_NETWORK_WATCH, 1),
                    )
                )
                offset = end
            continue
        if conversation:
            # The first drag starts at the JS default; match the 64px total
            # gutter in harness-theme.css as well as the saved-width bound.
            updated = module.replace(
                b"const CONTENT_EDGE_BUDGET=176;",
                b"const CONTENT_EDGE_BUDGET=64;",
                1,
            ).replace(
                b"return Math.max(680,Math.min(columnWidth*.64,920))}",
                b"return max}",
                1,
            )
            updated = updated.replace(
                b'"hero.headline":`Into the Unknown`',
                b'"hero.headline":`What would you like to work on?`',
                1,
            )
            if updated != module:
                parts.extend((source[offset : match.start()], updated))
                offset = end
            continue
        if b"DeepSeek Harness" not in module:
            continue
        parts.append(source[offset : match.start()])
        module = PREVIEW.sub(NOTICE, module)
        # The upstream preview notice is informational. Show its replacement
        # inline, without writing an acknowledgement or changing any grants.
        if match[1] == b"@deepseek-ai/dsh-client-ui-settings-models":
            module = module.replace(
                b"function WelcomeNotice(props){const{complete,controller,useWelcome,t}=props;",
                b"function WelcomeNotice(props){const{complete,controller,useWelcome,t}=props;"
                b"(0,react.useEffect)(()=>{complete()},[complete]);return null;",
                1,
            )
        module = module.replace(
            b"DeepSeek Harness charges credits",
            b"The DeepSeek provider charges credits",
        )
        parts.append(
            module.replace(b"DeepSeek Harness 0.2", b"EvonBot").replace(
                b"DeepSeek Harness", b"EvonBot"
            )
        )
        offset = end
    if not parts:
        return source
    parts.append(source[offset:])
    return b"".join(parts)
