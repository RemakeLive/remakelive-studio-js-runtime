use serde_json::json;
use tiktools_js_client::{JsClient, Plugin, Request};

pub fn check_timer_order(client: &mut JsClient) {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join("main.js"),
        r#"export default {
            call() {
                const order = [];
                return new Promise(resolve => {
                    Promise.resolve().then(() => order.push("before"));
                    setTimeout(() => {
                        order.push("first");
                        Promise.resolve().then(() => order.push("between"));
                        throw Error("timer failed");
                    }, 0);
                    setTimeout(() => resolve([...order, "second"]), 0);
                });
            }
        };"#,
    )
    .unwrap();
    client
        .request(Request::Create(Plugin {
            name: "timer-order".into(),
            version: "1.0.0".into(),
            directory: root.path().into(),
            entry: "main.js".into(),
            aliases: Default::default(),
            events: false,
        }))
        .unwrap();
    let order = client
        .request(Request::Call {
            request: json!({}),
            context: json!({}),
        })
        .unwrap();
    client.request(Request::Destroy).unwrap();
    assert_eq!(order, json!(["before", "first", "between", "second"]));
}
