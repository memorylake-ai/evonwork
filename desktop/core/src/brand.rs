//! Adapt only the pinned web UI modules. Leave third-party plugins and user data alone.
use regex::Regex;
use std::sync::LazyLock;

pub fn page(source: &str) -> String {
    static ICON: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"(?i)<link\b[^>]*href="\./(?:apple-touch-icon\.png|favicon(?:-dark)?\.svg)"[^>]*>"#,
        )
        .unwrap()
    });
    static TITLE: LazyLock<Regex> = LazyLock::new(|| Regex::new("<title>[^<]*</title>").unwrap());
    let html = TITLE.replace(source, "<title>EvonBot</title>");
    ICON.replace_all(&html,"").replacen("</head>",r#"<link rel="icon" href="/_evoninfer/brand.png" type="image/png"><link rel="stylesheet" href="/_evoninfer/harness-theme.css"><link rel="stylesheet" href="/_evoninfer/work-memory.css"><script defer src="/_evoninfer/work-memory.js"></script><script src="/_evoninfer/preview-source.js"></script><script src="/_evoninfer/work-artifacts.js"></script><script defer src="/_evoninfer/harness-theme.js"></script></head>"#,1)
}

fn update(name: &str, s: &str) -> Option<String> {
    let name = name.strip_prefix("@deepseek-ai/dsh-client-")?;
    let mut body = s.to_owned();
    match name {
        "connection" => {
            let anchor = "function watchBrowserNetwork(controller){";
            let local = r#"function watchBrowserNetwork(controller){if(["localhost","127.0.0.1","[::1]"].includes(globalThis.location?.hostname)){controller.setNetworkAvailable(true);return()=>{}}"#;
            return (!s.contains(local)).then(|| s.replacen(anchor, local, 1));
        }
        "ui-workspace" => {
            return Some(s.replacen(
                "{ref:wsPlusRef,type:",
                r#"{"data-evon-add-folder":true,ref:wsPlusRef,type:"#,
                1,
            ))
        }
        "ui-conversation" => {
            return Some(
                s.replacen(
                    "const CONTENT_EDGE_BUDGET=176;",
                    "const CONTENT_EDGE_BUDGET=64;",
                    1,
                )
                .replacen(
                    "return Math.max(680,Math.min(columnWidth*.64,920))}",
                    "return max}",
                    1,
                )
                .replacen(
                    r#""hero.headline":`Into the Unknown`"#,
                    r#""hero.headline":`What would you like to work on?`"#,
                    1,
                ),
            )
        }
        "ui-sidebar-documentpreview" if !s.contains("window.EvonArtifacts") => {
            let anchor = "if(!interactivePreview)return(0,react_jsx_runtime.jsx)(BasicHtmlFrame,";
            body=s.replacen(anchor,&format!("if(window.EvonArtifacts)return react.createElement(window.EvonArtifacts.Document,{{react,data:content.data,name:frameName}},resourceAddress);{anchor}"),1);
        }
        "ui-deliverables" if !s.contains("window.EvonArtifacts") => {
            let anchor = "inject:()=>({hooks:{changesDiff:diffs.state,presentedOpen:opener.state,";
            let tail="function DeliverablesTail(props){const matched=selectDeliverables(props);return matched===null?null:(0,react_jsx_runtime.jsx)(Deliverables,{...props,matched})}";
            if !s.contains(anchor) || !s.contains(tail) {
                return None;
            }
            body=s.replacen("`remote.session`,`sidebarRightTabs`","`remote.session`,`remote.workspaceFiles`,`sidebarRightTabs`",1)
        .replacen(anchor,&anchor.replace("hooks:","artifactFiles:ctx.remote.workspaceFiles,hooks:"),1)
        .replacen(tail,"function DeliverablesTail(props){const matched=selectDeliverables(props);const tail=matched===null?null:(0,react_jsx_runtime.jsx)(Deliverables,{...props,matched});if(!window.EvonArtifacts)return tail;const paths=[...(selectProducedFiles(props)??[]),...presentedForClosing(props).map(f=>f.path)];return react.createElement(react.Fragment,null,react.createElement(window.EvonArtifacts.Gallery,{...props,react,paths},props.sessionId),tail)}",1);
        }
        "ui-settings-models" if s.contains("DeepSeek Harness") => {
            let anchor =
                "function WelcomeNotice(props){const{complete,controller,useWelcome,t}=props;";
            body = s.replacen(
                anchor,
                &format!("{anchor}(0,react.useEffect)(()=>{{complete()}},[complete]);return null;"),
                1,
            );
        }
        "ui-layout"
        | "ui-settings-account"
        | "ui-plugin-manager"
        | "ui-sidebar-documentpreview" => {}
        _ => return None,
    }
    static NOTICE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"welcomeBody:`DeepSeek Harness 0\.2 is still in preview,[^`]*`").unwrap()
    });
    Some(NOTICE.replace_all(&body,"welcomeBody:`EvonBot works with the files in your selected workspace. Review tool approvals before proceeding. This version uses a preview agent runtime. Your conversations are saved on this computer.`")
    .replace("DeepSeek Harness charges credits","The DeepSeek provider charges credits")
    .replace("DeepSeek Harness 0.2","EvonBot").replace("DeepSeek Harness","EvonBot"))
}

pub fn modules(source: String) -> String {
    static MODULE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"window\.__ModuleLoader__\.load\(\{id:[`"]([@/a-zA-Z0-9_.-]+)[`"]"#).unwrap()
    });
    let mut groups = MODULE
        .captures_iter(&source)
        .filter(|m| {
            let i = m.get(0).unwrap().start();
            i == 0 || source.as_bytes()[i - 1] == b'\n'
        })
        .peekable();
    let mut output = String::new();
    let mut offset = 0;
    while let Some(m) = groups.next() {
        let start = m.get(0).unwrap().start();
        let end = groups
            .peek()
            .map_or(source.len(), |m| m.get(0).unwrap().start());
        if let Some(body) = update(&m[1], &source[start..end]) {
            output.push_str(&source[offset..start]);
            output.push_str(&body);
            offset = end;
        }
    }
    drop(groups);
    if offset == 0 {
        return source;
    }
    output.push_str(&source[offset..]);
    output
}
