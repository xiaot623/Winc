//! 悬停与导航合并多个语言服务器结果的应用测试。

use winc_editor::Command;

use super::interactive::count;
use super::*;

/// 可按模式返回不同悬停、导航、签名和符号结果的测试服务器。
///
/// `$3` 为模式：`hover=文本`、`empty-hover`、`error-hover`、`modified-hover`、`def=行`、
/// `empty-nav`、`error-nav`、`modified-nav`、`utf32`、`sig=文本`、`sym=文本`、`super=行`。
/// `$4` 在 `utf32` 或需要改写定义列时给出目标列。
const SERVER: &str = r#"#!/bin/sh
export LC_ALL=C
uri=$1
trace=$2
mode=$3
extra=$4
send() {
    printf 'Content-Length: %s\r\n\r\n%s' "${#1}" "$1"
}
reply() {
    id=${body#*'"id":'}
    id=${id%%,*}
    send "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":$1}"
}
reject() {
    id=${body#*'"id":'}
    id=${id%%,*}
    send "{\"jsonrpc\":\"2.0\",\"id\":$id,\"error\":{\"code\":$1,\"message\":\"$2\"}}"
}
encoding=utf-16
[ "$mode" = utf32 ] && encoding=utf-32
hover='from default'
case "$mode" in hover=*) hover=${mode#hover=} ;; esac
sig='main(value: i32)'
case "$mode" in sig=*) sig=${mode#sig=} ;; esac
sym='Server symbol'
case "$mode" in sym=*) sym=${mode#sym=} ;; esac
line=0
case "$mode" in def=*) line=${mode#def=} ;; super=*) line=${mode#super=} ;; esac
col=3
end=7
[ -n "$extra" ] && col=$extra && end=$((col + 4))
while IFS=' ' read -r header length && IFS= read -r blank; do
    body=$(/bin/dd bs=1 count="${length%?}" 2>/dev/null)
    printf '{"testPid":"%s",%s\n' "$$" "${body#\{}" >> "$trace"
    case "$body" in
        *'"method":"initialize"'*)
            send "{\"jsonrpc\":\"2.0\",\"id\":0,\"result\":{\"capabilities\":{\"positionEncoding\":\"$encoding\",\"definitionProvider\":true,\"declarationProvider\":true,\"implementationProvider\":true,\"typeDefinitionProvider\":true,\"referencesProvider\":true,\"hoverProvider\":true,\"typeHierarchyProvider\":true,\"signatureHelpProvider\":{\"triggerCharacters\":[\"(\",\",\"]},\"documentSymbolProvider\":true,\"textDocumentSync\":{\"openClose\":true,\"change\":2}}}}"
            ;;
        *'"method":"textDocument/didOpen"'*)
            send "{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{\"uri\":\"$uri\",\"version\":1,\"diagnostics\":[{\"range\":{\"start\":{\"line\":0,\"character\":3},\"end\":{\"line\":0,\"character\":7}},\"severity\":1,\"message\":\"Unexpected token\"}]}}"
            ;;
        *'"method":"textDocument/hover"'*)
            [ "$mode" = empty-hover ] && { reply null; continue; }
            [ "$mode" = error-hover ] && { reject -32603 failed; continue; }
            if [ "$mode" = modified-hover ]; then
                if [ -z "$modified" ]; then modified=1; reject -32801 modified; continue; fi
            fi
            reply "{\"contents\":{\"kind\":\"plaintext\",\"value\":\"$hover\"}}"
            ;;
        *'"method":"textDocument/definition"'*|*'"method":"textDocument/declaration"'*|*'"method":"textDocument/implementation"'*|*'"method":"textDocument/typeDefinition"'*|*'"method":"textDocument/references"'*)
            [ "$mode" = empty-nav ] && { reply '[]'; continue; }
            [ "$mode" = error-nav ] && { reject -32603 failed; continue; }
            if [ "$mode" = modified-nav ]; then
                if [ -z "$modified" ]; then modified=1; reject -32801 modified; continue; fi
            fi
            reply "[{\"uri\":\"$uri\",\"range\":{\"start\":{\"line\":$line,\"character\":$col},\"end\":{\"line\":$line,\"character\":$end}}}]"
            ;;
        *'"method":"textDocument/prepareTypeHierarchy"'*)
            reply "[{\"name\":\"Child\",\"kind\":5,\"uri\":\"$uri\",\"range\":{\"start\":{\"line\":0,\"character\":0},\"end\":{\"line\":0,\"character\":5}},\"selectionRange\":{\"start\":{\"line\":0,\"character\":0},\"end\":{\"line\":0,\"character\":5}}}]"
            ;;
        *'"method":"typeHierarchy/supertypes"'*)
            reply "[{\"name\":\"Base\",\"kind\":5,\"uri\":\"$uri\",\"range\":{\"start\":{\"line\":$line,\"character\":$col},\"end\":{\"line\":$line,\"character\":$end}},\"selectionRange\":{\"start\":{\"line\":$line,\"character\":$col},\"end\":{\"line\":$line,\"character\":$end}}}]"
            ;;
        *'"method":"textDocument/signatureHelp"'*)
            reply "{\"signatures\":[{\"label\":\"$sig\"}],\"activeParameter\":0}"
            ;;
        *'"method":"textDocument/documentSymbol"'*)
            reply "[{\"name\":\"$sym\",\"kind\":12,\"range\":{\"start\":{\"line\":0,\"character\":0},\"end\":{\"line\":2,\"character\":1}},\"selectionRange\":{\"start\":{\"line\":0,\"character\":3},\"end\":{\"line\":0,\"character\":7}}}]"
            ;;
        *'"method":"shutdown"'*) send '{"jsonrpc":"2.0","id":1,"result":null}' ;;
        *'"method":"exit"'*) exit 0 ;;
    esac
done
"#;

struct Pair {
    app: App,
    dir: PathBuf,
    first: PathBuf,
    second: PathBuf,
}

fn hover_text(app: &App) -> Vec<String> {
    app.lsp_hover_card()
        .map(|(_, lines)| {
            lines
                .iter()
                .map(|line| {
                    if line.is_rule() {
                        "---".to_owned()
                    } else {
                        line.text.clone()
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

fn start_one(name: &str, mode: &str, extra: &str) -> Pair {
    start_servers(name, &[(mode, extra)], None)
}

fn start_two(name: &str, first: (&str, &str), second: (&str, &str)) -> Pair {
    start_servers(name, &[first, second], None)
}

fn start_servers(name: &str, servers: &[(&str, &str)], source: Option<&str>) -> Pair {
    let dir = sample_folder(name);
    let file = dir.join("short.rs");
    if let Some(text) = source {
        std::fs::write(&file, text).unwrap();
    }
    let uri = winc_lsp::file_uri(&file).unwrap();
    let mut app = app_with(&file, false);
    app.config.lsp_enabled = Some(true);
    app.config.lsp_auto_start = Some(true);
    let mut traces = Vec::new();
    let mut commands = Vec::new();
    for (index, (mode, extra)) in servers.iter().enumerate() {
        let script = dir.join(format!("fake-ls-{index}"));
        let trace = dir.join(format!("messages-{index}.jsonl"));
        winc_backend::testing::write_script(&script, SERVER);
        let mut command = format!(
            "\"{}\" \"{uri}\" \"{}\" {mode}",
            script.display(),
            trace.display()
        );
        if !extra.is_empty() {
            command.push_str(&format!(" {extra}"));
        }
        commands.push(command.into());
        traces.push(trace);
    }
    app.config.lsp_commands.insert("rust".into(), commands);
    let id = app.editor.active().unwrap().id;
    app.probe_lsp(id, false);
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().lsp_attached()
            && traces.iter().all(|trace| {
                methods(trace)
                    .iter()
                    .any(|method| method == "textDocument/didOpen")
            })
    });
    app.jump_to(0, 3, 0);
    paint(&mut app);
    Pair {
        app,
        dir,
        first: traces[0].clone(),
        second: traces.get(1).cloned().unwrap_or_default(),
    }
}

fn finish(pair: Pair) {
    finish_server_fixture(pair.app, pair.dir);
}

fn ask_hover(app: &mut App) {
    app.show_lsp_hover();
    wait_for(app, |app| app.lsp_hover_card().is_some());
}

#[test]
fn one_server_hover_and_definition_keep_the_previous_result() {
    let mut pair = start_one("lsp-merge-single", "hover=only-one", "");
    ask_hover(&mut pair.app);
    assert_eq!(hover_text(&pair.app), ["only-one"]);
    assert_eq!(count(&pair.first, "textDocument/hover"), 1);

    pair.app.go_to_definition();
    let first = pair.first.clone();
    wait_for(&mut pair.app, |_| {
        count(&first, "textDocument/definition") == 1
    });
    wait_for(&mut pair.app, |app| {
        let doc = app.editor.active().unwrap();
        doc.text().pos_to_line_col(doc.selection.from()) == (0, 3)
    });
    assert!(pair.app.overlays.picker.places.is_none());
    finish(pair);
}

#[test]
fn hover_merges_servers_in_order_and_skips_empty_error_and_duplicates() {
    let mut pair = start_two(
        "lsp-merge-hover-both",
        ("hover=from-first", ""),
        ("hover=from-second", ""),
    );
    ask_hover(&mut pair.app);
    assert_eq!(hover_text(&pair.app), ["from-first", "---", "from-second"]);
    assert_eq!(count(&pair.first, "textDocument/hover"), 1);
    assert_eq!(count(&pair.second, "textDocument/hover"), 1);
    finish(pair);

    let mut pair = start_two(
        "lsp-merge-hover-empty",
        ("empty-hover", ""),
        ("hover=from-second", ""),
    );
    ask_hover(&mut pair.app);
    assert_eq!(hover_text(&pair.app), ["from-second"]);
    finish(pair);

    let mut pair = start_two(
        "lsp-merge-hover-error",
        ("error-hover", ""),
        ("hover=from-second", ""),
    );
    ask_hover(&mut pair.app);
    assert_eq!(hover_text(&pair.app), ["from-second"]);
    finish(pair);

    let mut pair = start_two(
        "lsp-merge-hover-dup",
        ("hover=same-text", ""),
        ("hover=same-text", ""),
    );
    ask_hover(&mut pair.app);
    assert_eq!(hover_text(&pair.app), ["same-text"]);
    finish(pair);
}

#[test]
fn hover_retries_content_modified_on_one_server_then_merges() {
    let mut pair = start_two(
        "lsp-merge-hover-modified",
        ("modified-hover", ""),
        ("hover=from-second", ""),
    );
    ask_hover(&mut pair.app);
    assert_eq!(
        hover_text(&pair.app),
        ["from default", "---", "from-second"]
    );
    assert_eq!(count(&pair.first, "textDocument/hover"), 2);
    assert_eq!(count(&pair.second, "textDocument/hover"), 1);
    finish(pair);
}

#[test]
fn definition_merges_unique_targets_and_dedups_converted_positions() {
    let mut pair = start_two("lsp-merge-def-both", ("def=0", ""), ("def=1", ""));
    pair.app.go_to_definition();
    wait_for(&mut pair.app, |app| app.overlays.picker.places.is_some());
    let places = pair.app.overlays.picker.places.as_ref().unwrap();
    assert_eq!(places.items.len(), 2);
    assert_eq!(places.items[0].line, 0);
    assert_eq!(places.items[1].line, 1);
    finish(pair);

    let mut pair = start_two("lsp-merge-def-empty", ("empty-nav", ""), ("def=1", ""));
    pair.app.go_to_definition();
    wait_for(&mut pair.app, |app| {
        app.editor
            .active()
            .unwrap()
            .text()
            .pos_to_line_col(app.editor.active().unwrap().selection.from())
            == (1, 3)
    });
    finish(pair);

    let mut pair = start_two("lsp-merge-def-error", ("error-nav", ""), ("def=1", ""));
    pair.app.go_to_definition();
    wait_for(&mut pair.app, |app| {
        app.editor
            .active()
            .unwrap()
            .text()
            .pos_to_line_col(app.editor.active().unwrap().selection.from())
            == (1, 3)
    });
    finish(pair);

    let source = "fn 😀main() {}\nfn call() { 😀main(); }\n";
    let mut pair = start_servers(
        "lsp-merge-def-encoding",
        &[("utf32", "4"), ("def=0", "5")],
        Some(source),
    );
    // 第二行 `fn call() { 😀main(); }` 中 `main` 的起点：ASCII 前缀 12 个字符再加表情。
    pair.app.jump_to(1, 13, 0);
    pair.app.go_to_definition();
    wait_for(&mut pair.app, |app| {
        let doc = app.editor.active().unwrap();
        doc.text().pos_to_line_col(doc.selection.from()) == (0, 4)
            && app.overlays.picker.places.is_none()
    });
    finish(pair);
}

#[test]
fn definition_retries_content_modified_on_one_server_then_merges() {
    let mut pair = start_two(
        "lsp-merge-def-modified",
        ("modified-nav", ""),
        ("def=1", ""),
    );
    pair.app.go_to_definition();
    wait_for(&mut pair.app, |app| app.overlays.picker.places.is_some());
    let places = pair.app.overlays.picker.places.as_ref().unwrap();
    assert_eq!(places.items.len(), 2);
    assert_eq!(count(&pair.first, "textDocument/definition"), 2);
    assert_eq!(count(&pair.second, "textDocument/definition"), 1);
    finish(pair);
}

#[test]
fn references_and_supertypes_merge_results_from_each_server() {
    let mut pair = start_two("lsp-merge-refs", ("def=0", ""), ("def=1", ""));
    pair.app.find_references();
    wait_for(&mut pair.app, |app| app.overlays.picker.places.is_some());
    assert_eq!(
        pair.app
            .overlays
            .picker
            .places
            .as_ref()
            .unwrap()
            .items
            .len(),
        2
    );
    finish(pair);

    let mut pair = start_two("lsp-merge-super", ("super=1", ""), ("super=2", ""));
    pair.app
        .go_to_lsp_symbol(winc_lsp::NavigationKind::Supertypes);
    wait_for(&mut pair.app, |app| app.overlays.picker.places.is_some());
    let places = pair.app.overlays.picker.places.as_ref().unwrap();
    assert_eq!(places.items.len(), 2);
    assert_eq!(count(&pair.first, "typeHierarchy/supertypes"), 1);
    assert_eq!(count(&pair.second, "typeHierarchy/supertypes"), 1);
    finish(pair);
}

#[test]
fn signature_and_symbols_still_ask_only_the_first_server() {
    let mut pair = start_two(
        "lsp-merge-signature-symbols",
        ("sig=from-first", ""),
        ("sig=from-second", ""),
    );
    pair.app.jump_to(0, 7, 0);
    pair.app.lsp_feature_tick(Instant::now());
    pair.app.run(Command::Insert("(".into()));
    pair.app.lsp_feature_tick(Instant::now());
    std::thread::sleep(Duration::from_millis(120));
    pair.app.lsp_feature_tick(Instant::now());
    wait_for(&mut pair.app, |app| app.lsp_signature_card().is_some());
    let card = pair.app.lsp_signature_card().unwrap();
    assert_eq!(card.lines[0].text, "from-first");
    assert_eq!(count(&pair.first, "textDocument/signatureHelp"), 1);
    assert_eq!(count(&pair.second, "textDocument/signatureHelp"), 0);

    pair.app.ask_lsp_symbols();
    wait_for(&mut pair.app, |app| {
        app.lsp_symbols(app.editor.active().unwrap()).is_some()
    });
    let symbols = pair
        .app
        .lsp_symbols(pair.app.editor.active().unwrap())
        .unwrap();
    assert_eq!(symbols[0].name, "Server symbol");
    assert_eq!(count(&pair.first, "textDocument/documentSymbol"), 1);
    assert_eq!(count(&pair.second, "textDocument/documentSymbol"), 0);
    finish(pair);
}
