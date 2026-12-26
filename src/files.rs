use async_channel::{Receiver, Sender};
use ruffle_core::indexmap::IndexMap;
use ruffle_core::backend::navigator::{
    ErrorResponse, NavigationMethod, NavigatorBackend, NullExecutor, NullSpawner, OwnedFuture, Request,
    SuccessResponse, fetch_path, resolve_url_with_relative_base_path,
};
use ruffle_core::loader::Error;
use ruffle_core::socket::{ConnectionState, SocketAction, SocketHandle};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration;
use url::{ParseError, Url};

pub struct Files {
    folder: PathBuf,
    spawner: NullSpawner,
}

impl Files {
    pub fn new(folder: PathBuf, executor: &NullExecutor) -> Self {
        Self { folder, spawner: executor.spawner() }
    }

    fn allowed(&self, url: &str) -> bool {
        self.resolve_url(url)
            .ok()
            .and_then(|url| url.to_file_path().ok())
            .and_then(|path| path.canonicalize().ok())
            .is_some_and(|path| path.starts_with(&self.folder))
    }
}

impl NavigatorBackend for Files {
    fn navigate_to_url(&self, _: &str, _: &str, _: Option<(NavigationMethod, IndexMap<String, String>)>) {}

    fn fetch(&self, request: Request) -> OwnedFuture<Box<dyn SuccessResponse>, ErrorResponse> {
        let url = request.url().to_owned();
        if self.allowed(&url) {
            return fetch_path(self, "Feather", &url, None);
        }
        Box::pin(async move {
            Err(ErrorResponse { url, error: Error::FetchError("not beside the movie".into()) })
        })
    }

    fn resolve_url(&self, url: &str) -> Result<Url, ParseError> {
        resolve_url_with_relative_base_path(self, self.folder.clone(), url)
    }

    fn spawn_future(&mut self, future: OwnedFuture<(), Error>) {
        self.spawner.spawn_local(future);
    }

    fn pre_process_url(&self, url: Url) -> Url {
        url
    }

    fn connect_socket(
        &mut self,
        _: String,
        _: u16,
        _: Duration,
        handle: SocketHandle,
        _: Receiver<Vec<u8>>,
        sender: Sender<SocketAction>,
    ) {
        let _ = sender.try_send(SocketAction::Connect(handle, ConnectionState::Failed));
    }
}

#[derive(Default)]
pub struct Details {
    pub url: Option<String>,
    pub parameters: Vec<(String, String)>,
}

impl Details {
    pub fn beside(movie: &Path) -> Result<Self, String> {
        let mut path = movie.as_os_str().to_owned();
        path.push(".json");
        let path = Path::new(&path);
        let Ok(text) = std::fs::read_to_string(path) else {
            return Ok(Self::default());
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let details: Value = serde_json::from_str(&text).map_err(|e| format!("{name}: {e}"))?;
        let url = match details.get("url") {
            None => None,
            Some(Value::String(url)) if Url::parse(url).is_ok() => Some(url.clone()),
            Some(_) => return Err(format!("{name}: \"url\" must be a web address")),
        };
        let parameters = match details.get("parameters") {
            None => Vec::new(),
            Some(Value::Object(all)) => all
                .iter()
                .map(|(key, value)| (key.clone(), value.as_str().map_or_else(|| value.to_string(), str::to_owned)))
                .collect(),
            Some(_) => return Err(format!("{name}: \"parameters\" must be a list of names and values")),
        };
        Ok(Self { url, parameters })
    }
}
