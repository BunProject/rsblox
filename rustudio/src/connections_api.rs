use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use crate::account::{Result, RobloxSession};
use crate::{assets, avatar_api::public_json};

const BASE: &str = "https://friends.roblox.com";

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Person {
    pub id: u64,
    pub name: String,
    pub display_name: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Presence {
    pub user_id: u64,
    pub user_presence_type: u8,
    pub last_location: Option<String>,
}

impl Presence {
    pub fn label(&self) -> &str {
        match self.user_presence_type {
            0 => "Offline",
            1 => "Online",
            2 => self.last_location.as_deref().filter(|s| !s.is_empty()).unwrap_or("In Experience"),
            3 => "In Studio",
            4 => "Invisible",
            _ => "",
        }
    }
}

#[derive(Deserialize)]
struct Data<T> { data: Vec<T> }
#[derive(Deserialize)]
struct Id { id: u64 }
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FriendIds {
    #[serde(alias = "PageItems")]
    page_items: Vec<Id>,
    #[serde(alias = "NextCursor")]
    next_cursor: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PeoplePage {
    pub data: Vec<Person>,
    pub next_page_cursor: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PeopleIdsPage { data: Vec<Id>, next_page_cursor: Option<String> }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SocialList { Connections, Followers, Following }

impl SocialList {
    pub const ALL: [Self; 3] = [Self::Connections, Self::Followers, Self::Following];

    pub fn label(self) -> &'static str {
        match self {
            Self::Connections => "Connections",
            Self::Followers => "Followers",
            Self::Following => "Following",
        }
    }
}

pub(crate) fn social_page(session: &RobloxSession, user: u64, list: SocialList, cursor: Option<&str>) -> Result<PeoplePage> {
    let route = match list {
        SocialList::Connections => "friends/find",
        SocialList::Followers => "followers",
        SocialList::Following => "followings",
    };
    let mut url = url::Url::parse(&format!("{BASE}/v1/users/{user}/{route}")).unwrap();
    url.query_pairs_mut().append_pair("limit", "50");
    if list == SocialList::Connections { url.query_pairs_mut().append_pair("userSort", "2"); }
    if let Some(cursor) = cursor { url.query_pairs_mut().append_pair("cursor", cursor); }
    if list == SocialList::Connections {
        let ids: FriendIds = session.get(url.as_str())?;
        return people(session, ids.page_items, ids.next_cursor);
    }
    let ids: PeopleIdsPage = session.get(url.as_str())?;
    people(session, ids.data, ids.next_page_cursor)
}

pub(crate) fn friends(session: &RobloxSession, cursor: Option<&str>) -> Result<PeoplePage> {
    social_page(session, session.profile.id, SocialList::Connections, cursor)
}

fn people(session: &RobloxSession, ids: Vec<Id>, cursor: Option<String>) -> Result<PeoplePage> {
    if ids.is_empty() { return Ok(PeoplePage { data: Vec::new(), next_page_cursor: cursor }); }
    let response = session.post("https://users.roblox.com/v1/users", &json!({
        "userIds": ids.iter().map(|p| p.id).collect::<Vec<_>>(), "excludeBannedUsers": true,
    }))?;
    let names: Data<Person> = crate::diagnostics::decode(response, "https://users.roblox.com/v1/users")?;
    let mut names = names.data.into_iter().map(|person| (person.id, person)).collect::<HashMap<_, _>>();
    let data = ids.into_iter().filter_map(|id| names.remove(&id.id)).collect();
    Ok(PeoplePage { data, next_page_cursor: cursor.filter(|c| !c.is_empty()) })
}

pub(crate) fn count(session: &RobloxSession) -> Result<u64> {
    #[derive(Deserialize)] struct Count { count: u64 }
    let count: Count = session.get(&format!("{BASE}/v1/users/{}/friends/count", session.profile.id))?;
    Ok(count.count)
}

pub(crate) fn requests(session: &RobloxSession, cursor: Option<&str>) -> Result<PeoplePage> {
    let mut url = url::Url::parse(&format!("{BASE}/v1/my/friends/requests")).unwrap();
    url.query_pairs_mut().append_pair("limit", "50").append_pair("friendRequestSort", "1");
    if let Some(cursor) = cursor { url.query_pairs_mut().append_pair("cursor", cursor); }
    // The friends service may omit legacy name fields. Resolve identities through Users.
    let requests: PeopleIdsPage = session.get(url.as_str())?;
    people(session, requests.data, requests.next_page_cursor)
}

pub(crate) fn presence(session: &RobloxSession, ids: &[u64]) -> Result<Vec<Presence>> {
    #[derive(Deserialize)] #[serde(rename_all = "camelCase")] struct Response { user_presences: Vec<Presence> }
    let mut result = Vec::new();
    for chunk in ids.chunks(50) {
        let value = session.post("https://presence.roblox.com/v1/presence/users", &json!({"userIds": chunk}))?;
        let response: Response = crate::diagnostics::decode(value, "https://presence.roblox.com/v1/presence/users")?;
        result.extend(response.user_presences);
    }
    Ok(result)
}

pub(crate) fn search(session: &RobloxSession, query: &str, cursor: Option<&str>) -> Result<PeoplePage> {
    let mut url = url::Url::parse("https://users.roblox.com/v1/users/search").unwrap();
    url.query_pairs_mut().append_pair("keyword", query.trim()).append_pair("limit", "10");
    if let Some(cursor) = cursor { url.query_pairs_mut().append_pair("cursor", cursor); }
    session.get(url.as_str())
}

pub(crate) fn statuses(session: &RobloxSession, people: &[Person]) -> Result<HashMap<u64, u8>> {
    if people.is_empty() { return Ok(HashMap::new()) }
    #[derive(Deserialize)] struct Status { id: u64, status: u8 }
    let ids = people.iter().map(|p| p.id.to_string()).collect::<Vec<_>>().join(",");
    let data: Data<Status> = session.get(&format!("{BASE}/v1/users/{}/friends/statuses?userIds={ids}", session.profile.id))?;
    Ok(data.data.into_iter().map(|s| (s.id, s.status)).collect())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Action { Request, Accept, Ignore, Remove }
impl Action {
    pub fn route(self, id: u64) -> String {
        let suffix = match self { Self::Request => "request-friendship", Self::Accept => "accept-friend-request", Self::Ignore => "decline-friend-request", Self::Remove => "unfriend" };
        format!("{BASE}/v1/users/{id}/{suffix}")
    }
}

#[derive(Clone, Copy, serde::Serialize)]
pub(crate) enum FriendshipOrigin { PlayerSearch, UserProfile }

pub(crate) fn act(session: &RobloxSession, id: u64, action: Action, origin: FriendshipOrigin) -> Result<()> {
    let body = match action { Action::Request => json!({"friendshipOriginSourceType": origin}), _ => json!({}) };
    let result = session.post(&action.route(id), &body)?;
    if result.get("isCaptchaRequired").and_then(Value::as_bool) == Some(true) {
        return Err("Roblox requires additional verification. Complete it on roblox.com, then retry this action.".into());
    }
    Ok(())
}

pub(crate) fn headshots(ids: &[u64], size: u16) -> Vec<(u64, egui::ColorImage)> {
    #[derive(Deserialize)] #[serde(rename_all = "camelCase")]
    struct Thumbnail { target_id: u64, image_url: Option<String>, state: String }
    let mut images = Vec::new();
    for chunk in ids.chunks(50) {
        let ids = chunk.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
        let result: Result<Data<Thumbnail>> = public_json(&format!("https://thumbnails.roblox.com/v1/users/avatar-headshot?userIds={ids}&size={size}x{size}&format=Png&isCircular=true"));
        if let Ok(result) = result {
            for row in result.data {
                if row.state != "Completed" { continue }
                if let Some(url) = row.image_url && let Ok(image) = assets::image(&url) { images.push((row.target_id, image)); }
            }
        }
    }
    images
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn documented_pagination_and_official_client_mutation_routes() {
        assert_eq!(serde_json::to_value(FriendshipOrigin::UserProfile).unwrap(), "UserProfile");
        assert_eq!(serde_json::to_value(FriendshipOrigin::PlayerSearch).unwrap(), "PlayerSearch");
        for key in ["PageItems", "pageItems"] {
            let value = json!({key:[{"id":123}],"NextCursor":"cursor"});
            let page: FriendIds = serde_json::from_value(value).unwrap();
            assert_eq!(page.page_items[0].id, 123);
            assert_eq!(page.next_cursor.as_deref(), Some("cursor"));
        }
        let requests: PeopleIdsPage = crate::diagnostics::decode(json!({
            "data":[{"id":123,"name":null,"displayName":null}],"nextPageCursor":"next"
        }), "https://friends.roblox.com/v1/my/friends/requests").unwrap();
        assert_eq!(requests.data[0].id, 123);
        assert_eq!(requests.next_page_cursor.as_deref(), Some("next"));
        assert_eq!(Action::Accept.route(123), "https://friends.roblox.com/v1/users/123/accept-friend-request");
        assert!(Action::Request.route(123).ends_with("/request-friendship"));
        assert!(Action::Remove.route(123).ends_with("/unfriend"));
        let p: Presence = serde_json::from_value(json!({"userId":123,"userPresenceType":2,"lastLocation":"DOORS"})).unwrap();
        assert_eq!(p.label(), "DOORS");
    }

    #[test]
    #[ignore = "Requests a real public Roblox headshot and downloads its CDN image"]
    fn live_navigation_headshot_contract() {
        let images = headshots(&[1], 48);
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].0, 1);
        assert_eq!(images[0].1.size, [48, 48]);
    }
}
