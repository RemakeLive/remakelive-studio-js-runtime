use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tiktools_js_client::{FfiBackend, JsClient, Notification, Plugin, Request};

fn test_library() -> Arc<FfiBackend> {
    let path = std::env::var_os("JS_TEST_LIBRARY").expect("build js-ffi and set JS_TEST_LIBRARY");
    // SAFETY: the test driver supplies its own freshly built library.
    Arc::new(unsafe { FfiBackend::load(std::path::Path::new(&path)) }.unwrap())
}

#[test]
fn real_library_roundtrip() {
    let ffi = test_library();
    let events = Arc::new(Mutex::new(vec![]));
    let seen = events.clone();
    let mut client = JsClient::with_backend(
        ffi.clone(),
        Arc::new(move |event| {
            match event {
                Notification::Emit(v) => seen.lock().unwrap().push(v),
                Notification::Cancelled => return Ok(json!(false)),
                Notification::Log(text) => seen.lock().unwrap().push(json!(text)),
                _ => {}
            }
            Ok(Value::Null)
        }),
    );
    assert!(client
        .request(Request::Validate {
            source: "return {".into()
        })
        .is_err());
    assert_eq!(
        client
            .request(Request::Evaluate {
                source: "log('ok');return data.n + inputs.v".into(),
                event: json!({"data":{"n":40}}),
                inputs: json!({"v":2})
            })
            .unwrap(),
        json!(42)
    );
    let mut cancelled = JsClient::with_backend(ffi, Arc::new(|_| Ok(json!(true))));
    assert!(cancelled
        .request(Request::Scoped {
            source: "return 1".into(),
            event: Value::Null
        })
        .unwrap_err()
        .contains("cancel"));
    assert_eq!(
        client
            .request(Request::Scoped {
                source: "return {ok:true}".into(),
                event: Value::Null
            })
            .unwrap(),
        json!({"ok":true})
    );
    let dir = tempfile::tempdir().unwrap();
    // APFS rejects invalid UTF-8 filenames; Linux is the supported fixture
    // platform for byte-oriented plugin directories.
    #[cfg(target_os = "linux")]
    let plugin_dir = {
        use std::os::unix::ffi::OsStrExt;
        let mut bytes = dir.path().as_os_str().as_bytes().to_vec();
        bytes.extend_from_slice(b"/plugin-\xff");
        let path = std::path::PathBuf::from(std::ffi::OsStr::from_bytes(&bytes));
        std::fs::create_dir(&path).unwrap();
        path
    };
    #[cfg(not(target_os = "linux"))]
    let plugin_dir = dir.path().to_owned();
    std::fs::write(plugin_dir.join("dep.js"), "export const value = 0;").unwrap();
    std::fs::write(
        plugin_dir.join("index.js"),
        r#"import {emit} from "tiktools:events";
import {value} from "./dep.js";
 let n=0;
 export default { async call(){ emit({type:'test'}); return ++n + value; } };"#,
    )
    .unwrap();
    client
        .request(Request::Create(Plugin {
            name: "demo".into(),
            version: "1.0.0".into(),
            directory: plugin_dir,
            entry: "index.js".into(),
            aliases: Default::default(),
            events: true,
        }))
        .unwrap();
    for i in 1..=2 {
        assert_eq!(
            client
                .request(Request::Call {
                    request: json!({}),
                    context: json!({})
                })
                .unwrap(),
            json!(i)
        );
        client.request(Request::Pump).unwrap();
    }
    client.request(Request::Destroy).unwrap();
    assert!(client.request(Request::Pump).is_err());
    assert_eq!(
        *events.lock().unwrap(),
        vec![json!("ok"), json!({"type":"test"}), json!({"type":"test"})]
    );
}

// These two files would collide if either the protocol or the engine used
// lossy UTF-8 for an allowlisted path. APFS cannot create this fixture.
#[cfg(target_os = "linux")]
#[test]
fn native_aliases_preserve_distinct_path_bytes_through_the_module_url() {
    use std::{ffi::OsStr, fs, os::unix::ffi::OsStrExt, process::Command};

    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join(OsStr::from_bytes(b"plugin-\xff"));
    fs::create_dir(&directory).unwrap();
    let first = directory.join(OsStr::from_bytes(b"addon %\xfe.node"));
    let second = directory.join(OsStr::from_bytes(b"addon %\xfd.node"));
    let addon = root.path().join("fixture.node");
    let status = Command::new("cc")
        .args([
            "-std=c11",
            "-shared",
            "-fPIC",
            "tests/fixtures/module_url.c",
            "-o",
        ])
        .arg(&addon)
        .status()
        .unwrap();
    assert!(status.success());
    fs::rename(addon, &first).unwrap();
    fs::copy(&first, &second).unwrap();
    fs::write(
        directory.join("index.js"),
        r#"import first from "first";
           import { createRequire } from "module";
           const require = createRequire(import.meta.url);
           export default {call() { return [first, require("second")]; }};"#,
    )
    .unwrap();
    let mut client = JsClient::with_backend(test_library(), Arc::new(|_| Ok(Value::Null)));
    client
        .request(Request::Create(Plugin {
            name: "paths".into(),
            version: "1.0.0".into(),
            directory,
            entry: "index.js".into(),
            aliases: [("first".into(), first), ("second".into(), second)].into(),
            events: false,
        }))
        .unwrap();
    let result = client
        .request(Request::Call {
            request: json!({}),
            context: json!({}),
        })
        .unwrap();
    client.request(Request::Destroy).unwrap();
    let urls: [String; 2] = serde_json::from_value(result).unwrap();
    for (url, suffix) in urls.iter().zip(["%FE.node", "%FD.node"]) {
        assert!(url.starts_with("file:///"), "{url}");
        assert!(
            url.ends_with(&format!("/plugin-%FF/addon%20%25{suffix}")),
            "{url}"
        );
    }
}

mod support;

#[test]
fn candidate_drains_microtasks_between_timers_even_after_a_throw() {
    let mut client = JsClient::with_backend(test_library(), Arc::new(|_| Ok(Value::Null)));
    support::check_timer_order(&mut client);
}
