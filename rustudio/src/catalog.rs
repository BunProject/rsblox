use serde::Deserialize;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, mpsc};
use crate::account::{Result, RobloxSession};
use crate::avatar_api::public_json;
use crate::{assets, diagnostics};

const HOME: &str = "https://apis.roblox.com/discovery-api/omni-recommendation";
const CHARTS: &str = "https://apis.roblox.com/charts-api/v1/get-sorts";
const SEARCH: &str = "https://apis.roblox.com/search-api/omni-search";

#[derive(Clone, Debug)]
pub struct Experience {
    pub universe_id: u64,
    pub place_id: u64,
    pub name: String,
    pub creator: String,
    pub description: String,
    pub playing: Option<u64>,
    pub rating: Option<u64>,
    pub genre: String,
}

impl Experience {
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        self.name.to_lowercase().contains(&query)
            || self.creator.to_lowercase().contains(&query)
            || self.genre.to_lowercase().contains(&query)
    }
    pub fn url(&self) -> String { format!("https://www.roblox.com/games/{}", self.place_id) }
}

#[derive(Clone, Debug)]
pub(crate) struct Collection {
    pub id: String,
    pub title: String,
    pub games: Vec<u64>,
}
struct Page {
    games: Vec<Experience>,
    collections: Vec<Collection>,
    next: Option<String>,
}

enum Event {
    Page(Result<Page>, bool),
    Games(Vec<Game>),
    Image(u64, egui::ColorImage),
    ImageUnavailable(u64),
    ImagesDone(usize),
    Failed(String),
}

pub(crate) struct Feed {
    pub games: Vec<Experience>,
    pub collections: Vec<Collection>,
    pub textures: HashMap<u64, egui::TextureHandle>,
    pub loading: bool,
    pub errors: Vec<String>,
    pub pending_images: usize,
    pub next: Option<String>,
    session: Option<Arc<RobloxSession>>,
    session_id: String,
    generation: u64,
    requested: bool,
    offline: bool,
    image_requests: HashSet<u64>,
    image_unavailable: HashSet<u64>,
    image_queue: Vec<u64>,
    tx: mpsc::Sender<(u64, Event)>,
    rx: mpsc::Receiver<(u64, Event)>,
}

impl Feed {
    pub fn new(offline: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            games: Vec::new(), collections: Vec::new(), textures: HashMap::new(),
            loading: false, errors: Vec::new(), pending_images: 0, next: None,
            session: None, session_id: uuid::Uuid::new_v4().to_string(), generation: 0,
            requested: false, offline, image_requests: HashSet::new(), image_unavailable: HashSet::new(), image_queue: Vec::new(), tx, rx,
        }
    }
    pub fn set_search_session(&mut self, session: Option<Arc<RobloxSession>>) -> bool {
        let same = match (&self.session, &session) {
            (None, None) => true,
            (Some(current), Some(next)) => Arc::ptr_eq(current, next),
            _ => false,
        };
        if same { return false; }
        self.session = session;
        true
    }
    pub fn prepare_search(&mut self) {
        self.generation += 1;
        self.games.clear();
        self.collections.clear();
        self.textures.clear();
        self.image_requests.clear();
        self.image_unavailable.clear();
        self.image_queue.clear();
        self.pending_images = 0;
        self.errors.clear();
        self.next = None;
        self.loading = true;
    }

    pub fn search(&mut self, ctx: &egui::Context, query: &str, session: Option<Arc<RobloxSession>>) {
        self.loading = true;
        self.errors.clear();
        let mut url = url::Url::parse(SEARCH).unwrap();
        let session_id = uuid::Uuid::new_v4().to_string();
        url.query_pairs_mut().append_pair("searchQuery", query).append_pair("sessionId", &session_id)
            .append_pair("globalSessionId", &session_id).append_pair("verticalType", "blended");
        let (tx, ctx, generation) = (self.tx.clone(), ctx.clone(), self.generation);
        std::thread::spawn(move || {
            let result = match session {
                Some(session) => session.get::<SearchResponse>(url.as_str()),
                None => public_json::<SearchResponse>(url.as_str()),
            }.map(|response| Page {
                games: response.search_results.into_iter().flat_map(|group| match group {
                    SearchGroup::Game { contents } => contents,
                    SearchGroup::Other => Vec::new(),
                }).map(Experience::from).collect(),
                collections: Vec::new(), next: None,
            });
            let _ = tx.send((generation, Event::Page(result, false)));
            ctx.request_repaint();
        });
    }
    pub fn sync_session(&mut self, ctx: &egui::Context, session: Option<Arc<RobloxSession>>) {
        if self.offline { return }
        let same = matches!((&self.session, &session), (None, None))
            || matches!((&self.session, &session), (Some(a), Some(b)) if Arc::ptr_eq(a, b));
        if same && self.requested { return }
        self.session = session;
        self.generation += 1;
        self.games.clear(); self.collections.clear(); self.textures.clear();
        self.image_requests.clear(); self.image_unavailable.clear(); self.image_queue.clear(); self.pending_images = 0;
        self.loading = false; self.next = None;
        self.refresh(ctx);
    }
    pub fn ensure_loaded(&mut self, ctx: &egui::Context) {
        if !self.requested { self.refresh(ctx); }
    }
    pub fn refresh(&mut self, ctx: &egui::Context) {
        if self.offline || self.loading { return }
        self.generation += 1;
        self.session_id = uuid::Uuid::new_v4().to_string();
        self.image_requests.clear(); self.image_unavailable.clear(); self.image_queue.clear(); self.pending_images = 0;
        self.request(ctx, false);
    }
    pub fn more(&mut self, ctx: &egui::Context) {
        if self.offline || self.loading || self.next.is_none() { return }
        self.request(ctx, true);
    }
    fn request(&mut self, ctx: &egui::Context, append: bool) {
        self.loading = true; self.requested = true; self.errors.clear();
        let session = self.session.clone();
        let session_id = self.session_id.clone();
        let token = append.then(|| self.next.clone()).flatten();
        let (tx, ctx, generation) = (self.tx.clone(), ctx.clone(), self.generation);
        std::thread::spawn(move || {
            let result = discover(session.as_deref(), &session_id, token.as_deref());
            let _ = tx.send((generation, Event::Page(result, append)));
            ctx.request_repaint();
        });
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((generation, event)) = self.rx.try_recv() {
            if generation != self.generation { continue }
            match event {
                Event::Page(result, append) => {
                    self.loading = false;
                    match result {
                        Ok(page) => {
                            diagnostics::event("discovery", &format!("collections={} experiences={} append={append} personalized={}", page.collections.len(), page.games.len(), self.session.is_some()));
                            if !append { self.games.clear(); self.collections.clear(); }
                            for game in page.games {
                                if !self.games.iter().any(|old| old.universe_id == game.universe_id) { self.games.push(game); }
                            }
                            for collection in page.collections {
                                if let Some(old) = self.collections.iter_mut().find(|old| old.id == collection.id) {
                                    for id in collection.games { if !old.games.contains(&id) { old.games.push(id); } }
                                    continue;
                                }
                                self.collections.push(collection);
                            }
                            self.next = page.next.filter(|token| !token.is_empty());
                        }
                        Err(error) => { diagnostics::event("discovery", &error); self.errors.push(error); }
                    }
                }
                Event::Games(games) => {
                    for data in games {
                        if let Some(game) = self.games.iter_mut().find(|game| game.universe_id == data.id) {
                            game.place_id = data.root_place_id; game.name = data.name;
                            game.description = data.description.unwrap_or_default(); game.creator = data.creator.name;
                            game.playing = Some(data.playing);
                            if game.genre.is_empty() { game.genre = data.genre.unwrap_or_default(); }
                        }
                    }
                }
                Event::Image(id, image) => { self.textures.insert(id, ctx.load_texture(format!("experience-{id}"), image, egui::TextureOptions::LINEAR)); }
                Event::ImageUnavailable(id) => { self.image_unavailable.insert(id); }
                Event::ImagesDone(count) => self.pending_images -= count,
                Event::Failed(error) => self.errors.push(error),
            }
        }
    }
    pub fn image_unavailable(&self, id: u64) -> bool { self.offline || self.image_unavailable.contains(&id) }
    pub fn want_image(&mut self, id: u64) {
        if self.offline || self.loading || !self.image_requests.insert(id) { return }
        self.image_queue.push(id);
    }
    pub fn fetch_images(&mut self, ctx: &egui::Context) {
        if self.image_queue.is_empty() || self.pending_images > 0 { return }
        let ids = std::mem::take(&mut self.image_queue);
        self.pending_images += ids.len();
        let (tx, ctx, generation) = (self.tx.clone(), ctx.clone(), self.generation);
        std::thread::spawn(move || {
            let send = |event| { let _ = tx.send((generation, event)); ctx.request_repaint(); };
            for chunk in ids.chunks(50) {
                let ids = chunk.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
                let metadata: Result<Envelope<Game>> = public_json(&format!("https://games.roblox.com/v1/games?universeIds={ids}"));
                match metadata { Ok(data) => send(Event::Games(data.data)), Err(error) => send(Event::Failed(error)) }
                let started = std::time::Instant::now();
                let mut requested = chunk.to_vec();
                while !requested.is_empty() {
                    let ids = requested.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
                    let images: Result<Envelope<Thumbnail>> = public_json(&format!("https://thumbnails.roblox.com/v1/games/icons?universeIds={ids}&returnPolicy=PlaceHolder&size=420x420&format=Png&isCircular=false"));
                    let images = match images {
                        Ok(images) => images.data,
                        Err(error) => {
                            send(Event::Failed(error));
                            for id in requested { send(Event::ImageUnavailable(id)); }
                            break;
                        }
                    };
                    for id in &requested {
                        if !images.iter().any(|image| image.target_id == *id) { send(Event::ImageUnavailable(*id)); }
                    }
                    requested = images.iter().filter(|image| image.state == "Pending").map(|image| image.target_id).collect();
                    for batch in images.chunks(8) {
                        std::thread::scope(|scope| {
                            for image in batch {
                                if image.state == "Pending" { continue; }
                                if image.state != "Completed" {
                                    send(Event::ImageUnavailable(image.target_id));
                                    continue;
                                }
                                let Some(url) = &image.image_url else { send(Event::ImageUnavailable(image.target_id)); continue; };
                                let send = &send;
                                scope.spawn(move || match assets::image(url) {
                                    Ok(data) => send(Event::Image(image.target_id, data)),
                                    Err(error) => { send(Event::Failed(error)); send(Event::ImageUnavailable(image.target_id)); },
                                });
                            }
                        });
                    }
                    if started.elapsed() >= std::time::Duration::from_secs(30) {
                        for id in requested { send(Event::ImageUnavailable(id)); }
                        break;
                    }
                    if !requested.is_empty() { std::thread::sleep(std::time::Duration::from_secs(1)); }
                }
            }
            send(Event::ImagesDone(ids.len()));
        });
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(crate) enum Identifier { Number(u64), Text(String) }
impl Identifier {
    pub(crate) fn text(&self) -> String {
        match self { Self::Number(id) => id.to_string(), Self::Text(id) => id.clone() }
    }
}
fn numeric_id<'de, D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<u64, D::Error> {
    match Identifier::deserialize(deserializer)? {
        Identifier::Number(id) => Ok(id),
        Identifier::Text(id) => id.parse().map_err(serde::de::Error::custom),
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiscoveryGame {
    #[serde(deserialize_with = "numeric_id")]
    universe_id: u64,
    #[serde(deserialize_with = "numeric_id")]
    root_place_id: u64,
    name: String,
    player_count: Option<u64>,
    total_up_votes: Option<u64>,
    total_down_votes: Option<u64>,
    genre_l1: Option<String>,
}
impl From<DiscoveryGame> for Experience {
    fn from(game: DiscoveryGame) -> Self {
        let rating = game.total_up_votes.zip(game.total_down_votes).and_then(|(up, down)| {
            (up + down > 0).then(|| up * 100 / (up + down))
        });
        Self { universe_id: game.universe_id, place_id: game.root_place_id, name: game.name,
            creator: String::new(), description: String::new(), playing: game.player_count, rating,
            genre: game.genre_l1.unwrap_or_default() }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchResponse { search_results: Vec<SearchGroup> }
#[derive(Deserialize)]
#[serde(tag = "contentGroupType")]
enum SearchGroup {
    Game { contents: Vec<SearchGame> },
    #[serde(other)]
    Other,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchGame {
    #[serde(deserialize_with = "numeric_id")]
    universe_id: u64,
    #[serde(deserialize_with = "numeric_id")]
    root_place_id: u64,
    name: String,
    #[serde(default)] creator_name: String,
    #[serde(default)] description: String,
    player_count: Option<u64>,
    total_up_votes: Option<u64>,
    total_down_votes: Option<u64>,
}
impl From<SearchGame> for Experience {
    fn from(game: SearchGame) -> Self {
        let rating = game.total_up_votes.zip(game.total_down_votes).and_then(|(up, down)|
            (up + down > 0).then(|| up * 100 / (up + down)));
        Self { universe_id: game.universe_id, place_id: game.root_place_id, name: game.name,
            creator: game.creator_name, description: game.description, playing: game.player_count, rating, genre: String::new() }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChartsPage { sorts: Vec<ChartSort>, next_sorts_page_token: Option<String> }
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChartSort { sort_id: String, sort_display_name: String, #[serde(default)] games: Vec<DiscoveryGame> }
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HomePage { sorts: Vec<HomeSort>, content_metadata: HomeMetadata, next_page_token: Option<String>, #[serde(default)] is_session_expired: bool }
#[derive(Deserialize)]
struct HomeMetadata { #[serde(rename = "Game", default)] games: HashMap<String, DiscoveryGame> }
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HomeSort {
    topic_id: Identifier,
    topic: String,
    recommendation_list: Option<Vec<Recommendation>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Recommendation { content_type: String, content_id: Identifier }

fn discover(session: Option<&RobloxSession>, session_id: &str, token: Option<&str>) -> Result<Page> {
    if let Some(session) = session {
        let mut body = json!({"pageType":"Home", "sessionId":session_id, "supportedTreatmentTypes":["Carousel"]});
        if let Some(token) = token { body["nextPageToken"] = json!(token); }
        return home(diagnostics::decode(session.post(HOME, &body)?, HOME)?);
    }
    let mut url = url::Url::parse(CHARTS).unwrap();
    url.query_pairs_mut().append_pair("sessionId", session_id).append_pair("device", "computer").append_pair("country", "all");
    if let Some(token) = token { url.query_pairs_mut().append_pair("sortsPageToken", token); }
    let response: ChartsPage = public_json(url.as_str())?;
    Ok(charts(response))
}
fn charts(response: ChartsPage) -> Page {
    let mut page = Page { games: Vec::new(), collections: Vec::new(), next: response.next_sorts_page_token };
    for sort in response.sorts {
        if sort.games.is_empty() { continue }
        let ids = sort.games.iter().map(|game| game.universe_id).collect();
        page.games.extend(sort.games.into_iter().map(Experience::from));
        page.collections.push(Collection { id: sort.sort_id, title: sort.sort_display_name, games: ids });
    }
    page
}
fn home(response: HomePage) -> Result<Page> {
    if response.is_session_expired { return Err("Your Home session expired. Refresh experiences to continue.".into()); }
    let mut page = Page { games: Vec::new(), collections: Vec::new(), next: response.next_page_token };
    for sort in response.sorts {
        let mut ids = Vec::new();
        let Some(recommendations) = sort.recommendation_list else { continue };
        for item in recommendations {
            if item.content_type != "Game" { continue }
            let id = item.content_id.text().parse::<u64>().map_err(|_| "Roblox returned an invalid Home experience ID.")?;
            if !response.content_metadata.games.contains_key(&id.to_string()) {
                return Err("Roblox returned a Home recommendation without experience metadata. Export the log from Settings.".into());
            }
            ids.push(id);
        }
        if ids.is_empty() { continue }
        page.collections.push(Collection { id: sort.topic_id.text(), title: sort.topic, games: ids });
    }
    let mut games = response.content_metadata.games;
    page.games = page.collections.iter().flat_map(|collection| &collection.games)
        .filter_map(|id| games.remove(&id.to_string())).map(Experience::from).collect();
    Ok(page)
}

pub(crate) fn experiences(ids: &[u64], session: Option<&RobloxSession>) -> Result<Vec<Experience>> {
    let mut games = HashMap::new();
    for chunk in ids.chunks(50) {
        let ids = chunk.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
        let url = format!("https://games.roblox.com/v1/games?universeIds={ids}");
        let page: Envelope<Game> = match session { Some(session) => session.get(&url), None => public_json(&url) }?;
        games.extend(page.data.into_iter().map(|game| (game.id, Experience {
            universe_id: game.id, place_id: game.root_place_id, name: game.name,
            description: game.description.unwrap_or_default(), creator: game.creator.name,
            playing: Some(game.playing), rating: None, genre: game.genre.unwrap_or_default(),
        })));
    }
    Ok(ids.iter().filter_map(|id| games.remove(id)).collect())
}

#[derive(Deserialize)]
struct Envelope<T> { data: Vec<T> }
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Game { id: u64, root_place_id: u64, name: String, description: Option<String>, playing: u64, creator: Creator, genre: Option<String> }
#[derive(Deserialize)]
struct Creator { name: String }
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Thumbnail { target_id: u64, image_url: Option<String>, state: String }

pub fn compact(value: u64) -> String {
    match value {
        1_000_000.. => format!("{:.1}M", value as f64 / 1_000_000.0),
        1_000.. => format!("{:.1}K", value as f64 / 1_000.0),
        _ => value.to_string(),
    }
}

#[cfg(test)]
pub(crate) fn test_experiences() -> Vec<Experience> {
    [(1686885941,4924922222,"Brookhaven RP","Brookhaven by Voldex","Roleplay"),
     (994732206,2753915549,"Blox Fruits","Gamer Robot Inc","RPG"),
     (383310974,920587237,"Adopt Me!","Uplift Games","Roleplay"),
     (6035872082,17625359962,"RIVALS","Nosniy Games","Shooter"),
     (7436755782,126884695634066,"Grow a Garden","The Garden Game","Simulation"),
     (7326934954,79546208627805,"99 Nights in the Forest","Grandma's Favourite Games","Survival"),
     (5750914919,16732694052,"Fisch","Fisching","Simulation"),
     (2440500124,6516141723,"DOORS","LSPLASH","Survival"),
     (5361032378,15532962292,"Sol's RNG","Sol's Studio","Simulation")]
    .into_iter().map(|(universe_id,place_id,name,creator,genre)| Experience {
        universe_id, place_id, name:name.into(), creator:creator.into(), genre:genre.into(),
        description:String::new(), playing:None, rating:None,
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nullable_game_descriptions_keep_the_batch_and_normalize_at_ingress() {
        let ctx = egui::Context::default();
        let mut feed = Feed::new(true);
        feed.games = test_experiences()[..2].to_vec();
        feed.games[0].genre.clear();
        let response: Envelope<Game> = diagnostics::decode(json!({"data": [
            {"id":feed.games[0].universe_id,"rootPlaceId":10,"name":"Without description","description":null,"playing":0,"creator":{"name":"Creator"},"genre":null},
            {"id":feed.games[1].universe_id,"rootPlaceId":20,"name":"With description","description":"Actual description","playing":3,"creator":{"name":"Creator"},"genre":"All"}
        ]}), "https://games.roblox.com/v1/games").unwrap();
        feed.tx.send((feed.generation, Event::Games(response.data))).unwrap();
        feed.poll(&ctx);
        assert_eq!(feed.games[0].name, "Without description");
        assert!(feed.games[0].description.is_empty());
        assert!(feed.games[0].genre.is_empty());
        assert_eq!(feed.games[0].place_id, 10);
        assert_eq!(feed.games[1].description, "Actual description");
        assert_eq!(feed.games[1].playing, Some(3));
        assert!(feed.errors.is_empty());
    }

    #[test]
    fn global_search_decodes_game_groups_and_ignores_other_content() {
        let response: SearchResponse = diagnostics::decode(json!({"searchResults": [
            {"contentGroupType": "User", "contents": [{"id": 4, "name": "Player"}]},
            {"contentGroupType": "Game", "contents": [
                {"universeId": "42", "rootPlaceId": 99, "name": "A result", "creatorName": "Creator", "playerCount": 100, "totalUpVotes": 9, "totalDownVotes": 1}
            ]}
        ]}), SEARCH).unwrap();
        let games = response.search_results.into_iter().flat_map(|group| match group {
            SearchGroup::Game { contents } => contents,
            SearchGroup::Other => Vec::new(),
        }).map(Experience::from).collect::<Vec<_>>();
        assert_eq!(games.len(), 1);
        assert_eq!((games[0].universe_id, games[0].place_id, games[0].name.as_str(), games[0].creator.as_str(), games[0].rating),
            (42, 99, "A result", "Creator", Some(90)));
    }

    #[test]
    fn search_discards_previous_query_results() {
        let ctx = egui::Context::default();
        let mut feed = Feed::new(false);
        feed.prepare_search();
        let previous = feed.generation;
        feed.prepare_search();
        feed.tx.send((previous, Event::Page(Ok(Page { games: test_experiences(), collections: Vec::new(), next: None }), false))).unwrap();
        feed.poll(&ctx);
        assert!(feed.games.is_empty());
        assert!(feed.loading);
    }

    #[test]
    fn failed_images_are_tracked_per_query_and_stale_failures_are_ignored() {
        let ctx = egui::Context::default();
        let mut feed = Feed::new(false);
        feed.prepare_search();
        let previous = feed.generation;
        feed.prepare_search();
        feed.tx.send((previous, Event::ImageUnavailable(42))).unwrap();
        feed.poll(&ctx);
        assert!(!feed.image_unavailable(42));
        feed.tx.send((feed.generation, Event::ImageUnavailable(42))).unwrap();
        feed.poll(&ctx);
        assert!(feed.image_unavailable(42));
        assert!(!feed.image_unavailable(43));
        feed.prepare_search();
        assert!(!feed.image_unavailable(42));
    }

    #[test]
    #[ignore = "requires the public Roblox search service"]
    fn live_global_search_returns_experiences() {
        let ctx = egui::Context::default();
        let mut feed = Feed::new(false);
        feed.prepare_search();
        feed.search(&ctx, "blox fruits", None);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while feed.loading && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(50));
            feed.poll(&ctx);
        }
        assert!(!feed.loading, "search did not finish");
        assert!(feed.errors.is_empty(), "{:?}", feed.errors);
        assert!(feed.games.iter().any(|game| game.universe_id == 994732206 && game.place_id == 2753915549));
        feed.want_image(994732206);
        feed.fetch_images(&ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while feed.pending_images > 0 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(50));
            feed.poll(&ctx);
        }
        assert_eq!(feed.pending_images, 0, "image request did not finish");
        assert!(feed.errors.is_empty(), "{:?}", feed.errors);
        assert!(feed.textures.contains_key(&994732206), "completed search icon not loaded");
    }

    #[test]
    fn discovery_preserves_server_collections_ids_and_missing_metrics() {
        let value = json!({"sorts":[{"topicId":2,"topic":"Continue","recommendationList":[{"contentType":"Game","contentId":"42"}]}],
            "contentMetadata":{"Game":{"42":{"universeId":"42","rootPlaceId":99,"name":"Returned by Roblox"}}},"nextPageToken":"next"});
        let page = home(diagnostics::decode(value, HOME).unwrap()).unwrap();
        assert_eq!(page.collections[0].title, "Continue");
        assert_eq!(page.collections[0].games, vec![42]);
        assert_eq!(page.games[0].place_id, 99);
        assert!(page.games[0].playing.is_none() && page.games[0].rating.is_none());
        assert_eq!(page.next.as_deref(), Some("next"));
    }
    #[test]
    fn nullable_home_recommendations_do_not_discard_other_collections() {
        let value = json!({
            "sorts": [
                {"topicId":1,"topic":"Continue","recommendationList":[{"contentType":"Game","contentId":42}]},
                {"topicId":2,"topic":"Empty","recommendationList":[]},
                {"topicId":3,"topic":"Other content"},
                {"topicId":4,"topic":"Connections","recommendationList":null},
                {"topicId":5,"topic":"More experiences","recommendationList":[{"contentType":"Game","contentId":"43"}]}
            ],
            "contentMetadata":{"Game":{
                "42":{"universeId":42,"rootPlaceId":99,"name":"First experience"},
                "43":{"universeId":"43","rootPlaceId":100,"name":"Second experience"}
            }},
            "nextPageToken":"next"
        });
        let page = home(diagnostics::decode(value.clone(), HOME).unwrap()).unwrap();
        assert_eq!(page.collections.iter().map(|collection| collection.id.as_str()).collect::<Vec<_>>(), ["1", "5"]);
        assert_eq!(page.games.iter().map(|game| game.universe_id).collect::<Vec<_>>(), [42, 43]);
        assert_eq!(page.next.as_deref(), Some("next"));

        let mut malformed = value;
        malformed["sorts"][3]["recommendationList"] = json!({"unexpected":"object"});
        let error = diagnostics::decode::<HomePage>(malformed, HOME).err().unwrap();
        assert!(error.contains("sorts[3].recommendationList"));
    }
    #[test]
    fn stale_discovery_and_images_cannot_reappear_after_generation_changes() {
        let ctx = egui::Context::default();
        let mut feed = Feed::new(true);
        feed.generation = 2;
        feed.tx.send((1, Event::Page(Ok(Page { games: test_experiences(), collections: Vec::new(), next: Some("old".into()) }), false))).unwrap();
        feed.tx.send((1, Event::Image(1, egui::ColorImage::filled([1,1], egui::Color32::WHITE)))).unwrap();
        feed.poll(&ctx);
        assert!(feed.games.is_empty() && feed.textures.is_empty() && feed.next.is_none());
        let games = test_experiences();
        assert!(games[0].matches("  BROOKHAVEN  ") && games[0].matches("voldex") && games[0].matches("roleplay"));
        assert!(!games[0].matches("blox fruits"));
        assert_eq!(compact(12_300), "12.3K");
    }
    #[test]
    #[ignore = "read-only live Windows-client Charts API and pagination"]
    fn live_discovery_contract() {
        let id = uuid::Uuid::new_v4().to_string();
        let page = discover(None, &id, None).unwrap();
        assert!(!page.collections.is_empty() && !page.games.is_empty());
        let next = discover(None, &id, page.next.as_deref()).unwrap();
        assert!(!next.collections.is_empty());
        assert_ne!(page.collections[0].id, next.collections[0].id);
    }
}
