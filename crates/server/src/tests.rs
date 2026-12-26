use super::*;
use base64::engine::general_purpose::STANDARD;
use std::{io::Read, net::TcpStream};

// Drive only this HTTP module against a real temporary catalog and ephemeral loopback listener.
struct Fixture {
    server: Server,
    catalog: Catalog,
    root: tempfile::TempDir,
    viewer: String,
    editor: String,
    agent: String,
    public: i64,
    private: i64,
    gif: Vec<u8>,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let state = root.path().join("state");
        let catalog = Catalog::open(&state).unwrap();
        let library = |name: &str| {
            let path = root.path().join(name);
            fs::create_dir(&path).unwrap();
            catalog.add_library(name, &path).unwrap()
        };
        let visible = library("visible");
        let hidden = library("hidden");
        let gif = STANDARD
            .decode("R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==")
            .unwrap();
        for lib in [&visible, &hidden] {
            let file = lib.path.join(format!("{}.gif", lib.name));
            fs::write(&file, &gif).unwrap();
            let stats = catalog.import(lib.id, &[file], false, |_| true).unwrap();
            assert_eq!(stats.done, 1);
        }
        let token = |role: &str| Grant::issue(role.into(), role.into(), vec![visible.id]);
        let (read, viewer) = token("viewer");
        let (write, editor) = token("editor");
        let (mcp, agent) = token("agent");
        let server = start(
            catalog.clone(),
            Config {
                port: 0,
                upload: true,
                grants: vec![read, write, mcp],
                ..Default::default()
            },
            &state,
        )
        .unwrap();
        Self {
            server,
            catalog,
            root,
            viewer,
            editor,
            agent,
            public: visible.id,
            private: hidden.id,
            gif,
        }
    }

    fn send(&self, request: &str, extra: &str, data: &[u8], status: u16) -> String {
        let port = self.server.port();
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(8)))
            .unwrap();
        write!(stream, "{request} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n{extra}Content-Length: {}\r\n\r\n",data.len()).unwrap();
        stream.write_all(data).unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).unwrap();
        let response = String::from_utf8_lossy(&bytes).into_owned();
        assert!(
            response.starts_with(&format!("HTTP/1.1 {status} ")),
            "{request} returned {response}"
        );
        response
    }

    fn request(&self, request: &str, token: &str, data: Value, status: u16) -> Value {
        let headers =
            format!("Authorization: Bearer {token}\r\nContent-Type: application/json\r\n");
        let response = self.send(request, &headers, data.to_string().as_bytes(), status);
        serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap()
    }
}

#[test]
fn scope_credentials_and_media() {
    let f = Fixture::new();
    f.send("GET /api/session", "", &[], 401);
    f.send(
        "GET /api/session",
        "Origin: https://other.invalid\r\n",
        &[],
        403,
    );
    let login = json!({"token":f.viewer}).to_string();
    let result = f.send(
        "POST /api/login",
        "Content-Type: application/json\r\n",
        login.as_bytes(),
        200,
    );
    assert!(!result.contains(&f.viewer));
    let cookie = result
        .lines()
        .find_map(|line| line.strip_prefix("set-cookie: "))
        .unwrap();
    assert!(cookie.contains("HttpOnly"));
    let header = format!("Cookie: {}\r\n", cookie.split(';').next().unwrap());
    let session = f.send("GET /api/session", &header, &[], 200);
    assert!(session.contains("visible") && !session.contains("hidden"));
    let page = f.request("POST /api/search", &f.viewer, json!({}), 200);
    assert_eq!(page["total"], 1);
    let a = &page["items"][0];
    assert!(a.get("path").is_none() && a.get("hash").is_none());
    let id = a["id"].as_i64().unwrap();
    let hidden = f
        .catalog
        .query(&catalog::Query {
            libraries: vec![f.private],
            ..Default::default()
        })
        .unwrap()
        .items[0]
        .id;
    for mode in ["file", "download", "thumb"] {
        f.send(
            &format!("GET /api/assets/{hidden}/{mode}"),
            &header,
            &[],
            404,
        );
    }
    f.request(
        "POST /api/facets",
        &f.viewer,
        json!({"libraries":[f.private]}),
        403,
    );
    let reply = f.send(
        &format!("GET /api/assets/{id}/file"),
        &format!("{header}Range: bytes=0-2\r\n"),
        &[],
        206,
    );
    assert!(reply.ends_with("GIF"));
    f.send(&format!("GET /api/assets/{id}/thumb"), &header, &[], 200);
    f.send("POST /api/logout", &header, &[], 200);
    f.send("GET /api/session", &header, &[], 401);
    let audit = fs::read_to_string(f.root.path().join("state/access.jsonl")).unwrap();
    assert!(!audit.contains(&f.viewer) && audit.contains("login"));
}

#[test]
fn writes_mcp_and_upload() {
    let f = Fixture::new();
    let page = f.request("POST /api/search", &f.viewer, json!({}), 200);
    let id = page["items"][0]["id"].as_i64().unwrap();
    let revision = f.catalog.get(id).unwrap().revision;
    let change = json!({"ids":[id],"patch":{"rating":4,"expected_revision":revision}});
    f.request("PATCH /api/assets", &f.viewer, change.clone(), 403);
    let tools = json!({"jsonrpc":"2.0","id":1,"method":"tools/list"});
    let listed = f.request("POST /mcp", &f.viewer, tools, 200);
    assert!(!listed.to_string().contains("update_assets"));
    let edit = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"update_assets","arguments":change}});
    assert!(
        f.request("POST /mcp", &f.viewer, edit.clone(), 200)
            .get("error")
            .is_some()
    );
    assert_eq!(f.catalog.get(id).unwrap().rating, 0);
    assert!(
        f.request("POST /mcp", &f.agent, edit, 200)
            .get("result")
            .is_some()
    );
    assert_eq!(f.catalog.get(id).unwrap().rating, 4);
    f.request("PATCH /api/assets", &f.editor, change, 409);
    let headers = format!("Authorization: Bearer {}\r\n", f.editor);
    let target = format!("POST /api/upload?library_id={}&name=", f.public);
    f.send(&format!("{target}..%2Fimg.gif"), &headers, &f.gif, 400);
    f.send(
        &format!("{target}image.gif"),
        &headers,
        b"not an image at all",
        415,
    );
    f.send(&format!("{target}uploaded.gif"), &headers, &f.gif, 200);
    let uploaded = f.request(
        "POST /api/search",
        &f.viewer,
        json!({"text":"uploaded"}),
        200,
    );
    assert_eq!(uploaded["total"], 1);
}
