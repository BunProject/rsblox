use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use egui::{RichText, Vec2};
use serde::Deserialize;

use crate::account::{Result, RobloxSession};
use crate::avatar_api::public_json;
use crate::{catalog, connections_api, style};
use crate::connections_api::{PeoplePage, Person, SocialList};
use std::collections::HashMap;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Identity {
    id: u64,
    name: String,
    display_name: String,
    is_banned: bool,
    description: String,
    has_verified_badge: bool,
}

const PLATFORM_URL: &str = "https://apis.roblox.com/profile-platform-api/v1/profiles/get";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Platform { component_ordering: Vec<Component>, components: Components }

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Hash)]
enum Component {
    UserProfileHeader, About, Actions, CurrentlyWearing, Experiences, ProfileBackground, Inventory, FavoriteExperiences,
    #[serde(other)] Other,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Components {
    #[serde(rename = "UserProfileHeader")]
    header: Option<Header>,
    about: Option<About>,
    actions: Option<ProfileActions>,
    currently_wearing: Option<CurrentlyWearing>,
    experiences: Option<FeaturedExperiences>,
    inventory: Option<CurrentlyWearing>,
    favorite_experiences: Option<FeaturedExperiences>,
}

#[derive(Clone, Deserialize)]
struct ProfileActions { buttons: Vec<ActionButton>, contextual: ContextualActions }

#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum ContextualActions { Flat(Vec<ProfileAction>), Grouped(Vec<Vec<ProfileAction>>) }

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActionButton {
    #[serde(rename = "type")] action: ProfileAction,
    sub_actions: Option<Vec<ProfileAction>>,
    disabled_reason: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
enum ProfileAction {
    AddFriend, AcceptFriendRequest, IgnoreFriendRequest, Unfriend, Block, Unblock,
    PendingFriendRequest, CannotAddFriend, EditAvatar, EditProfile, EditAlias, Report, Chat,
    Follow, Unfollow, EditAppearance, EditEmotes, SwitchAvatar, EditBackground,
    ViewInventory, ViewFavorites,
    QrCode,
    #[serde(other)] Other,
}

impl ProfileAction {
    fn label(self) -> Option<&'static str> {
        Some(match self {
            Self::AddFriend | Self::CannotAddFriend => "Connect",
            Self::AcceptFriendRequest => "Accept",
            Self::IgnoreFriendRequest => "Ignore",
            Self::Unfriend => "Remove connection",
            Self::Block => "Block",
            Self::Unblock => "Unblock",
            Self::PendingFriendRequest => "Pending",
            Self::EditAvatar => "Edit Avatar",
            Self::EditProfile => "Edit Profile",
            Self::EditAppearance => "Edit Appearance",
            Self::EditEmotes => "Edit Emotes",
            Self::SwitchAvatar => "Switch Avatar",
            Self::EditBackground => "Edit Background",
            Self::Report => "Report",
            Self::EditAlias => "Customize name",
            Self::Chat => "Chat",
            Self::ViewInventory => "Inventory",
            Self::ViewFavorites => "Favorites",
            Self::QrCode => "QR Code",
            Self::Follow | Self::Unfollow | Self::Other => return None,
        })
    }

    fn enabled(self, can_edit: bool, can_alias: bool) -> bool {
        let supported = matches!(self, Self::AddFriend | Self::AcceptFriendRequest | Self::IgnoreFriendRequest
            | Self::Unfriend | Self::Block | Self::Unblock | Self::EditAvatar | Self::EditProfile | Self::EditAlias | Self::SwitchAvatar | Self::EditEmotes | Self::QrCode)
            || (matches!(self, Self::Report | Self::ViewInventory | Self::ViewFavorites) && cfg!(not(target_os = "android")));
        supported && (!matches!(self, Self::EditAvatar | Self::EditProfile | Self::SwitchAvatar | Self::EditEmotes | Self::QrCode) || can_edit)
            && (self != Self::EditAlias || can_alias)
    }

    fn notice(self) -> &'static str {
        match self {
            Self::AddFriend => "Connection request sent.",
            Self::AcceptFriendRequest => "Connection request accepted.",
            Self::IgnoreFriendRequest => "Connection request ignored.",
            Self::Unfriend => "Connection removed.",
            Self::Block => "User blocked.",
            Self::Unblock => "User unblocked.",
            _ => unreachable!(),
        }
    }

    fn execute(self, session: &RobloxSession, user: u64) -> Result<()> {
        let connection = match self {
            Self::AddFriend => Some(connections_api::Action::Request),
            Self::AcceptFriendRequest => Some(connections_api::Action::Accept),
            Self::IgnoreFriendRequest => Some(connections_api::Action::Ignore),
            Self::Unfriend => Some(connections_api::Action::Remove),
            _ => None,
        };
        if let Some(connection) = connection {
            return connections_api::act(session, user, connection, connections_api::FriendshipOrigin::UserProfile);
        }
        let route = match self { Self::Block => "block-user", Self::Unblock => "unblock-user", _ => unreachable!() };
        session.post(&format!("https://apis.roblox.com/user-blocking-api/v1/users/{user}/{route}"), &serde_json::json!({}))?;
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct About {
    name: Option<String>,
    description: Option<String>,
    social_links: Option<HashMap<String, SocialLink>>,
    name_history: Option<Vec<String>>,
    join_date_time: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AliasNames { alias: Option<String>, display_name: Option<String> }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AliasProfiles { profile_details: Vec<AliasProfile> }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AliasProfile { user_id: u64, names: AliasNames }

impl AliasProfiles {
    fn for_user(self, user: u64) -> Result<AliasNames> {
        self.profile_details.into_iter().find(|profile| profile.user_id == user)
            .map(|profile| profile.names).ok_or_else(|| "Profile names are unavailable. Try again.".into())
    }
}

#[derive(Deserialize)]
struct AliasReply { status: AliasStatus }

#[derive(Deserialize)]
enum AliasStatus { Success, Moderated, #[serde(other)] Other }

impl AliasReply {
    fn accepted(self) -> Result<()> {
        match self.status {
            AliasStatus::Success => Ok(()),
            AliasStatus::Moderated => Err("This nickname isn't allowed. Try a different nickname.".into()),
            AliasStatus::Other => Err("Roblox did not accept this nickname. Try again.".into()),
        }
    }
}

#[derive(Deserialize)]
struct SocialLink { target: Option<String> }

#[derive(Deserialize)]
struct CurrentlyWearing { assets: Vec<ItemRef> }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FeaturedExperiences { experiences: Vec<UniverseRef> }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UniverseRef { universe_id: u64 }

#[derive(Clone, Copy, Debug, Deserialize, serde::Serialize, PartialEq, Eq, Hash)]
enum ItemType { Asset, Bundle }

impl ItemType {
    fn favorite_url(self, user: u64, id: u64) -> String {
        let path = match self { Self::Asset => "assets", Self::Bundle => "bundles" };
        format!("https://catalog.roblox.com/v1/favorites/users/{user}/{path}/{id}/favorite")
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItemRef { asset_id: u64, item_type: ItemType }

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    id: u64,
    item_type: ItemType,
    name: String,
    price: Option<u64>,
    lowest_resale_price: Option<u64>,
    #[serde(default)] is_off_sale: bool,
    description: Option<String>,
    creator_name: Option<String>,
    creator_type: Option<String>,
    creator_target_id: Option<u64>,
    favorite_count: Option<u64>,
    price_status: Option<String>,
    #[serde(default)] bundled_items: Vec<BundleItem>,
}

#[derive(Clone, Deserialize)]
struct BundleItem {
    id: u64,
    name: String,
    #[serde(rename = "type")] kind: BundleItemType,
}

#[derive(Clone, Copy, Deserialize)]
enum BundleItemType { Asset, Bundle, #[serde(other)] Other }

impl Item {
    fn image_key(&self) -> crate::avatar_api::ImageKey {
        match self.item_type {
            ItemType::Asset => crate::avatar_api::ImageKey::Asset(self.id),
            ItemType::Bundle => crate::avatar_api::ImageKey::Bundle(self.id),
        }
    }

    fn off_sale(&self) -> bool { self.is_off_sale || self.price_status.as_deref() == Some("OffSale") }

    fn price_label(&self) -> String {
        if self.off_sale() { return "Off Sale".into(); }
        match self.price.or(self.lowest_resale_price.filter(|price| *price > 0)) {
            Some(0) => "Free".into(),
            Some(price) => format!("R$ {price}"),
            None if self.price_status.as_deref() == Some("NoResellers") => "No Resellers".into(),
            None => "Price unavailable".into(),
        }
    }

    fn compare_worn(a: &Self, b: &Self) -> std::cmp::Ordering {
        let a_price = a.price.or(a.lowest_resale_price).unwrap_or(0);
        let b_price = b.price.or(b.lowest_resale_price).unwrap_or(0);
        a.off_sale().cmp(&b.off_sale())
            .then_with(|| (a_price == 0).cmp(&(b_price == 0)))
            .then_with(|| b_price.cmp(&a_price))
            .then_with(|| a.id.cmp(&b.id))
    }
}

#[derive(Default)]
struct Wearing {
    items: Vec<Item>,
    revision: u64,
    requested: bool,
    loading: bool,
    error: Option<String>,
}

#[derive(Default)]
struct ItemFavorite {
    value: Option<bool>,
    loading: bool,
    writing: bool,
    error: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Header {
    user_id: u64,
    names: Names,
    counts: Counts,
    is_verified: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Names { primary_name: String, username: String }

impl Names {
    fn refresh(&mut self, previous: &rustudio_account::Profile, current: &rustudio_account::Profile) {
        if self.primary_name == previous.display_name {
            self.primary_name.clone_from(&current.display_name);
            self.username.clone_from(&current.name);
            return;
        }
        if self.primary_name == previous.name { self.primary_name.clone_from(&current.name); }
        self.username.clone_from(&current.name);
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Counts {
    friends_count: u64,
    followers_count: u64,
    followings_count: u64,
    is_friends_count_enabled: Option<bool>,
    is_followers_count_enabled: Option<bool>,
    is_followings_count_enabled: Option<bool>,
}

impl Counts {
    fn row(&self, list: SocialList) -> (u64, bool) {
        let (count, enabled) = match list {
            SocialList::Connections => (self.friends_count, self.is_friends_count_enabled),
            SocialList::Followers => (self.followers_count, self.is_followers_count_enabled),
            SocialList::Following => (self.followings_count, self.is_followings_count_enabled),
        };
        (count, enabled.unwrap_or(true))
    }
}

pub(crate) fn platform_body(user: u64, essential: bool) -> serde_json::Value {
    serde_json::json!({
        "profileId": user, "profileType": "User",
        "components": [{"component": "UserProfileHeader"}, {"component": "About"}, {"component": "Actions"},
            {"component": "CurrentlyWearing"}, {"component": "Experiences"}, {"component": "ProfileBackground"},
            {"component": "Inventory"}, {"component": "FavoriteExperiences"}],
        "includeComponentOrdering": true,
        "onlyEssentialComponents": essential,
    })
}

fn platform(session: Option<&RobloxSession>, user: u64, essential: bool) -> Result<Platform> {
    let body = platform_body(user, essential);
    match session {
        Some(session) => crate::diagnostics::decode(session.post(PLATFORM_URL, &body)?, PLATFORM_URL),
        None => crate::avatar_api::public_post_json(PLATFORM_URL, &body),
    }
}

fn wearing_items(session: Option<&RobloxSession>, references: &[ItemRef]) -> Result<Vec<Item>> {
    #[derive(Deserialize)]
    struct Items { data: Vec<Item> }
    let mut items = Vec::new();
    for chunk in references.chunks(50) {
        let body = serde_json::json!({ "items": chunk.iter().map(|item|
            serde_json::json!({"id": item.asset_id, "itemType": item.item_type})).collect::<Vec<_>>() });
        let url = "https://catalog.roblox.com/v1/catalog/items/details";
        let page: Items = match session {
            Some(session) => crate::diagnostics::decode(session.post(url, &body)?, url),
            None => crate::avatar_api::public_post_json(url, &body),
        }?;
        items.extend(page.data);
    }
    items.sort_by(Item::compare_worn);
    Ok(items)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreationPage {
    data: Vec<Creation>,
    next_page_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Creation {
    id: u64,
    name: String,
    description: String,
    root_place: Option<Place>,
}

#[derive(Deserialize)]
struct Place { id: u64 }

#[derive(Default)]
struct ProfileEditor {
    generation: u64,
    bio: Option<String>,
    draft: String,
    loading: bool,
    saving: bool,
    error: Option<String>,
    name_draft: String,
    name_revision: u64,
    name_due: Option<Instant>,
    name_validating: bool,
    name_valid: bool,
    name_error: Option<String>,
    username_loading: bool,
    username_error: Option<String>,
    username_shortfall: Option<u64>,
    #[cfg(not(target_os = "android"))]
    username_ready: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Tab { About, AboutDetails, EditProfile, EditBio, EditDisplayName, Creations, People(SocialList), Item(ItemType, u64) }

pub(crate) enum Action {
    Back, Avatar(u64), Experience(u64), Profile(u64), Login,
    SwitchAvatar,
    EditEmotes,
    #[cfg(not(target_os = "android"))] EditPhoto,
    QrCode,
    #[cfg(not(target_os = "android"))] Report(u64),
    #[cfg(not(target_os = "android"))] Username,
    #[cfg(not(target_os = "android"))] Inventory(u64),
    #[cfg(not(target_os = "android"))] Favorites(u64),
}

enum Event {
    Identity(u64, Option<rustudio_account::Profile>, Result<Box<Identity>>),
    Header(u64, Result<Box<Platform>>),
    Supplement(u64, Result<Box<Platform>>),
    Mutation(u64, ProfileAction, Result<()>),
    Bio(u64, u64, Result<Identity>),
    BioSaved(u64, u64, Result<String>),
    NameValidated(u64, u64, u64, Result<()>),
    NameSaved(u64, u64, Result<String>),
    AliasNames(u64, u64, Result<AliasNames>),
    AliasSaved(u64, u64, Result<AliasReply>),
    #[cfg(not(target_os = "android"))]
    UsernameAccess(u64, u64, Result<u64>),
    #[cfg(not(target_os = "android"))]
    UsernameResumed(u64, u64, Result<rustudio_account::Profile>),
    Wearing(u64, u64, Result<Vec<Item>>),
    Item(u64, Result<Box<Item>>),
    ItemFavorite(u64, (ItemType, u64), Result<bool>),
    Featured(u64, u64, Result<Vec<catalog::Experience>>),
    ItemImages(u64, Result<Vec<(crate::avatar_api::ImageKey, egui::ColorImage)>>),
    Portrait(u64, Option<egui::ColorImage>),
    Creations(u64, bool, String, Result<CreationPage>),
    People(u64, bool, Result<PeoplePage>),
    PeopleImages(u64, Vec<(u64, egui::ColorImage)>),
}

pub(crate) struct Profile {
    scroll_namespace: egui::Id,
    user: Option<u64>,
    identity: Option<Identity>,
    identity_revision: u64,
    header: Option<Header>,
    header_loading: bool,
    header_requested: bool,
    header_error: Option<String>,
    body_loading: bool,
    body_error: Option<String>,
    writing: Option<ProfileAction>,
    confirm: Option<ProfileAction>,
    action_notice: Option<String>,
    action_error: Option<String>,
    editor: ProfileEditor,
    alias_open: bool,
    alias_names: Option<AliasNames>,
    alias_changed: bool,
    account_generation: u64,
    component_ordering: Vec<Component>,
    platform_refresh: bool,
    platform_received: [Vec<Component>; 2],
    platform_failed: bool,
    sections: Components,
    wearing: Wearing,
    item: Option<Item>,
    item_history: Vec<(Item, u64)>,
    item_revision: u64,
    item_visit: u64,
    item_loading: bool,
    item_error: Option<String>,
    item_favorites: HashMap<(ItemType, u64), ItemFavorite>,
    featured: catalog::Feed,
    featured_revision: u64,
    featured_requested: bool,
    featured_loading: bool,
    featured_error: Option<String>,
    item_images: HashMap<crate::avatar_api::ImageKey, egui::TextureHandle>,
    item_images_requested: std::collections::HashSet<crate::avatar_api::ImageKey>,
    item_images_loading: usize,
    item_images_error: Option<String>,
    portrait: Option<egui::TextureHandle>,
    loading: bool,
    portrait_loading: bool,
    tab: Tab,
    about_visit: u64,
    errors: Vec<String>,
    creations: catalog::Feed,
    creations_generation: u64,
    creations_requested: bool,
    creations_loading: bool,
    creations_error: Option<String>,
    cursor: Option<String>,
    session: Option<Arc<RobloxSession>>,
    viewer_names: Option<rustudio_account::Profile>,
    request_names: Option<rustudio_account::Profile>,
    social_return: Tab,
    people_generation: u64,
    people_visit: u64,
    people: Vec<Person>,
    people_cursor: Option<String>,
    people_loading: bool,
    people_requested: bool,
    people_error: Option<String>,
    people_images_loading: usize,
    people_textures: HashMap<u64, egui::TextureHandle>,
    tx: mpsc::Sender<Event>,
    rx: mpsc::Receiver<Event>,
    offline: bool,
}

impl Profile {
    pub fn new(offline: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            scroll_namespace: egui::Id::new(uuid::Uuid::new_v4()),
            user: None, identity: None, header: None, header_loading: false, header_requested: false,
            header_error: None, account_generation: 0, portrait: None,
            identity_revision: 0,
            body_loading: false, body_error: None,
            writing: None, confirm: None, action_notice: None, action_error: None,
            editor: ProfileEditor::default(),
            alias_open: false, alias_names: None, alias_changed: false,
            platform_refresh: false, platform_received: Default::default(), platform_failed: false,
            component_ordering: Vec::new(), sections: Components::default(), wearing: Wearing::default(),
            item: None, item_history: Vec::new(), item_revision: 0, item_visit: 0, item_loading: false, item_error: None,
            item_favorites: HashMap::new(),
            featured: catalog::Feed::new(offline), featured_requested: false, featured_loading: false, featured_error: None,
            featured_revision: 0,
            item_images: HashMap::new(), item_images_requested: std::collections::HashSet::new(),
            item_images_loading: 0, item_images_error: None,
            loading: false, portrait_loading: false, tab: Tab::About, about_visit: 0, errors: Vec::new(),
            creations: catalog::Feed::new(offline), creations_generation: 0, creations_requested: false,
            creations_loading: false, creations_error: None, cursor: None,
            viewer_names: None, request_names: None,
            session: None, social_return: Tab::About, people_generation: 0, people: Vec::new(),
            people_visit: 0,
            people_cursor: None, people_loading: false, people_requested: false, people_error: None,
            people_images_loading: 0, people_textures: HashMap::new(),
            tx, rx, offline,
        }
    }

    pub fn open(&mut self, ctx: &egui::Context, user: u64) {
        *self = Self::new(self.offline);
        self.user = Some(user);
        self.load_identity(ctx);
    }

    #[cfg(not(target_os = "android"))]
    pub fn refresh_photo(&mut self, ctx: &egui::Context) { self.load_identity(ctx); }

    fn load_identity(&mut self, ctx: &egui::Context) {
        if self.offline { return; }
        self.identity_revision += 1;
        self.loading = true;
        self.portrait_loading = true;
        self.errors.clear();
        let user = self.user.unwrap();
        let names = self.session.as_ref().map(|session| session.names());
        let revision = self.identity_revision;
        let (tx, context) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = public_json::<Identity>(&format!("https://users.roblox.com/v1/users/{user}")).and_then(|identity| {
                if identity.id != user { return Err("Profile information is unavailable.".into()); }
                Ok(Box::new(identity))
            });
            let _ = tx.send(Event::Identity(revision, names, result));
            context.request_repaint();
        });
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let image = connections_api::headshots(&[user], 420).into_iter().next().map(|(_, image)| image);
            let _ = tx.send(Event::Portrait(revision, image));
            ctx.request_repaint();
        });
    }

    pub fn busy(&self) -> bool {
        self.item_favorites.values().any(|favorite| favorite.loading) || self.item_loading || self.editor.loading || self.editor.name_validating || self.editor.name_due.is_some() || self.editor.saving || self.writing.is_some() || self.wearing.loading || self.featured_loading || self.featured.pending_images > 0 || self.item_images_loading > 0 || self.people_loading || self.people_images_loading > 0 || self.loading || self.header_loading || self.body_loading || self.portrait_loading || self.creations_loading || self.creations.pending_images > 0
    }

    pub fn experience(&self, id: u64) -> Option<&catalog::Experience> {
        self.creations.games.iter().chain(&self.featured.games).find(|game| game.universe_id == id)
    }

    pub fn user_id(&self) -> Option<u64> { self.user }
    pub fn portrait(&self) -> Option<&egui::TextureHandle> { self.portrait.as_ref() }
    pub fn take_alias_change(&mut self) -> bool { std::mem::take(&mut self.alias_changed) }

    pub fn invalidate_names(&mut self, user: u64) {
        if self.user == Some(user) { self.header_requested = false; }
    }
    pub fn is_drilldown(&self) -> bool { self.tab != Tab::About }

    pub fn scroll_id(&self) -> egui::Id {
        let generation = match self.tab { Tab::People(_) => self.people_visit, Tab::AboutDetails => self.about_visit, Tab::Item(..) => self.item_visit, _ => 0 };
        self.scroll_namespace.with((self.tab, generation))
    }

    fn reset_people(&mut self) {
        self.people_generation += 1;
        self.people_visit += 1;
        self.people.clear();
        self.people_cursor = None;
        self.people_loading = false;
        self.people_requested = false;
        self.people_error = None;
        self.people_images_loading = 0;
        self.people_textures.clear();
    }

    fn clear_platform(&mut self) {
        self.account_generation += 1;
        self.platform_refresh = false;
        self.platform_received = Default::default();
        self.platform_failed = false;
        self.header = None;
        self.header_error = None;
        self.body_loading = false;
        self.body_error = None;
        self.writing = None;
        self.confirm = None;
        self.action_notice = None;
        self.action_error = None;
        self.editor = ProfileEditor::default();
        self.alias_open = false;
        self.alias_names = None;
        self.alias_changed = false;
        self.request_names = self.session.as_ref().map(|session| session.names());
        self.item_favorites.clear();
        self.component_ordering.clear();
        self.sections = Components::default();
        self.wearing = Wearing::default();
        self.featured = catalog::Feed::new(self.offline);
        self.featured_requested = false;
        self.featured_loading = false;
        self.featured_error = None;
        self.item_images.clear();
        self.item_images_requested.clear();
        self.item_images_loading = 0;
        self.item_images_error = None;
    }

    pub fn sync_session(&mut self, session: Option<Arc<RobloxSession>>) {
        let names = session.as_ref().map(|session| session.names());
        if matches!((&self.session, &session), (Some(current), Some(next)) if Arc::ptr_eq(current, next))
            || (self.session.is_none() && session.is_none()) {
            if let (Some(previous), Some(current)) = (&self.viewer_names, &names)
                && previous != current && self.user == Some(current.id) {
                if let Some(identity) = &mut self.identity {
                    identity.name.clone_from(&current.name);
                    identity.display_name.clone_from(&current.display_name);
                }
                if let Some(header) = &mut self.header { header.names.refresh(previous, current); }
            }
            self.viewer_names = names;
            return;
        }
        self.viewer_names = names;
        self.session = session;
        self.clear_platform();
        self.header_loading = false;
        self.header_requested = false;
        self.reset_people();
        self.item_revision += 1;
        self.item = None;
        self.item_history.clear();
        self.item_loading = false;
        self.item_error = None;
        if matches!(self.tab, Tab::EditProfile | Tab::EditBio | Tab::EditDisplayName | Tab::Item(..)) { self.tab = Tab::About; }
    }

    pub fn open_social(&mut self, list: SocialList) {
        if self.tab == Tab::People(list) { return; }
        if !matches!(self.tab, Tab::People(_)) { self.social_return = self.tab; }
        self.tab = Tab::People(list);
        self.reset_people();
    }

    pub fn close_drilldown(&mut self) -> bool {
        match self.tab {
            Tab::EditBio | Tab::EditDisplayName if self.editor.saving => return true,
            Tab::EditBio => { self.tab = Tab::EditProfile; self.editor.draft.clear(); self.editor.error = None; }
            Tab::EditDisplayName => {
                self.tab = Tab::EditProfile;
                self.editor.name_draft.clear();
                self.editor.name_revision += 1;
                self.editor.name_due = None;
                self.editor.name_validating = false;
                self.editor.name_error = None;
            }
            Tab::Item(..) => {
                self.item_revision += 1;
                self.item_loading = false;
                self.item_error = None;
                self.item = None;
                self.tab = Tab::About;
                if let Some((item, visit)) = self.item_history.pop() {
                    self.tab = Tab::Item(item.item_type, item.id);
                    self.item = Some(item);
                    self.item_visit = visit;
                }
            }
            Tab::EditProfile => {
                self.tab = Tab::About;
                self.editor.generation += 1;
                self.editor.username_loading = false;
                self.editor.username_shortfall = None;
                self.editor.loading = false;
                #[cfg(not(target_os = "android"))]
                { self.editor.username_ready = false; }
            }
            Tab::People(_) => self.tab = self.social_return,
            Tab::Creations | Tab::AboutDetails => self.tab = Tab::About,
            _ => return false,
        }
        true
    }

    fn merge_platform(&mut self, mut platform: Platform, essential: bool) {
        self.platform_received[usize::from(!essential)] = [
            platform.components.header.as_ref().map(|_| Component::UserProfileHeader),
            platform.components.about.as_ref().map(|_| Component::About),
            platform.components.actions.as_ref().map(|_| Component::Actions),
            platform.components.currently_wearing.as_ref().map(|_| Component::CurrentlyWearing),
            platform.components.experiences.as_ref().map(|_| Component::Experiences),
            platform.components.inventory.as_ref().map(|_| Component::Inventory),
            platform.components.favorite_experiences.as_ref().map(|_| Component::FavoriteExperiences),
        ].into_iter().flatten().collect();
        if platform.components.currently_wearing.is_some() || platform.components.inventory.is_some() {
            self.wearing.revision += 1;
            self.wearing.requested = false;
            self.wearing.loading = false;
        }
        if platform.components.experiences.is_some() || platform.components.favorite_experiences.is_some() {
            self.featured_revision += 1;
            self.featured_requested = false;
            self.featured_loading = false;
        }
        if let Some(mut header) = platform.components.header.take() {
            if let (Some(previous), Some(current)) = (&self.request_names, &self.viewer_names)
                && previous != current && self.user == Some(current.id) {
                header.names.refresh(previous, current);
            }
            self.header = Some(header);
            self.header_error = None;
        }
        self.component_ordering = platform.component_ordering;
        self.sections.about = platform.components.about.or(self.sections.about.take());
        self.sections.actions = platform.components.actions.or(self.sections.actions.take());
        self.sections.currently_wearing = platform.components.currently_wearing.or(self.sections.currently_wearing.take());
        self.sections.experiences = platform.components.experiences.or(self.sections.experiences.take());
        self.sections.inventory = platform.components.inventory.or(self.sections.inventory.take());
        self.sections.favorite_experiences = platform.components.favorite_experiences.or(self.sections.favorite_experiences.take());
    }

    fn load_header(&mut self, ctx: &egui::Context) {
        let Some(user) = self.user else { return; };
        self.header_requested = false;
        if self.offline || self.alias_open || self.header_loading || self.body_loading || self.editor.username_loading || self.editor.saving || self.writing.is_some() || self.item_favorites.values().any(|favorite| favorite.writing) { return; }
        self.account_generation += 1;
        self.platform_refresh = true;
        self.platform_received = Default::default();
        self.platform_failed = false;
        self.header_error = None;
        self.body_error = None;
        self.action_notice = None;
        self.action_error = None;
        self.request_names = self.session.as_ref().map(|session| session.names());
        self.wearing.loading = false;
        self.wearing.requested = true;
        self.featured_loading = false;
        self.featured_requested = true;
        self.item_images_loading = 0;
        self.item_images_requested.retain(|key| self.item_images.contains_key(key));
        self.item_favorites.retain(|_, favorite| !favorite.loading);
        self.header_requested = true;
        self.header_loading = true;
        self.body_loading = true;
        let (tx, ctx, generation, session) = (self.tx.clone(), ctx.clone(), self.account_generation, self.session.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Event::Header(generation, platform(session.as_deref(), user, true).map(Box::new)));
            ctx.request_repaint();
            let _ = tx.send(Event::Supplement(generation, platform(session.as_deref(), user, false).map(Box::new)));
            ctx.request_repaint();
        });
    }

    fn retry_details(&mut self, ctx: &egui::Context) {
        let Some(user) = self.user else { return; };
        if self.body_loading { return; }
        self.platform_refresh = true;
        self.platform_received[1].clear();
        self.body_loading = true;
        self.body_error = None;
        let (tx, ctx, generation, session) = (self.tx.clone(), ctx.clone(), self.account_generation, self.session.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Event::Supplement(generation, platform(session.as_deref(), user, false).map(Box::new)));
            ctx.request_repaint();
        });
    }

    pub fn close_dialog(&mut self) -> bool {
        if self.alias_open {
            if self.editor.saving { return true; }
            self.alias_open = false;
            self.alias_names = None;
            self.editor.generation += 1;
            self.editor.loading = false;
            self.editor.name_draft.clear();
            return true;
        }
        if self.editor.username_shortfall.take().is_some() { return true; }
        self.confirm.take().is_some()
    }

    fn mutate(&mut self, ctx: &egui::Context, action: ProfileAction) {
        let session = self.session.clone().unwrap();
        let user = self.user.unwrap();
        self.writing = Some(action);
        self.action_notice = None;
        self.action_error = None;
        let (tx, ctx, generation) = (self.tx.clone(), ctx.clone(), self.account_generation);
        std::thread::spawn(move || {
            let _ = tx.send(Event::Mutation(generation, action, action.execute(&session, user)));
            ctx.request_repaint();
        });
    }

    fn select_action(&mut self, ctx: &egui::Context, action: ProfileAction) -> Option<Action> {
        if self.session.is_none() { return Some(Action::Login); }
        #[cfg(not(target_os = "android"))]
        match action {
            ProfileAction::Report => return Some(Action::Report(self.user.unwrap())),
            ProfileAction::ViewInventory => return Some(Action::Inventory(self.user.unwrap())),
            ProfileAction::ViewFavorites => return Some(Action::Favorites(self.user.unwrap())),
            _ => {},
        }
        if action == ProfileAction::EditAvatar { return Some(Action::Avatar(self.user.unwrap())); }
        if action == ProfileAction::SwitchAvatar { return Some(Action::SwitchAvatar); }
        if action == ProfileAction::EditEmotes { return Some(Action::EditEmotes); }
        if action == ProfileAction::QrCode { return Some(Action::QrCode); }
        if action == ProfileAction::EditProfile {
            self.tab = Tab::EditProfile;
            self.load_bio(ctx);
            return None;
        }
        if action == ProfileAction::EditAlias { self.load_alias(ctx); return None; }
        if action == ProfileAction::Block { self.confirm = Some(action); return None; }
        self.mutate(ctx, action);
        None
    }

    fn show_actions(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let actions = self.sections.actions.as_ref().unwrap().clone();
        let mut selected = None;
        let enabled = !self.offline && !self.header_loading && !self.body_loading && self.writing.is_none();
        let can_edit = self.session.as_ref().is_none_or(|session| Some(session.profile.id) == self.user);
        let can_alias = self.session.as_ref().is_none_or(|session| Some(session.profile.id) != self.user);
        ui.horizontal_wrapped(|ui| {
            for button in actions.buttons {
                let sub_actions = button.sub_actions.unwrap_or_default();
                let Some(label) = button.action.label() else { continue; };
                let control = match button.action {
                    ProfileAction::AddFriend | ProfileAction::AcceptFriendRequest | ProfileAction::EditAppearance => egui::Button::new(RichText::new(label).color(style::TEXT)).fill(style::BLUE),
                    _ => egui::Button::new(label),
                };
                let button_enabled = enabled && button.disabled_reason.is_none()
                    && (button.action.enabled(can_edit, can_alias)
                        || (button.action == ProfileAction::EditAppearance && can_edit && sub_actions.iter().any(|action| action.label().is_some())));
                let response = ui.add_enabled(button_enabled, control.min_size(Vec2::new(120.0, 36.0)));
                if button.action == ProfileAction::EditAppearance {
                    egui::Popup::menu(&response).show(|ui| {
                        for action in sub_actions {
                            let Some(label) = action.label() else { continue; };
                            if ui.add_enabled(button_enabled && action.enabled(can_edit, can_alias), egui::Button::new(label)).clicked() {
                                selected = Some(action);
                                ui.close();
                            }
                        }
                    });
                    continue;
                }
                if response.clicked() { selected = Some(button.action); }
            }
            let groups: Vec<Vec<_>> = match actions.contextual {
                ContextualActions::Flat(actions) => vec![actions], ContextualActions::Grouped(groups) => groups,
            }.into_iter()
                .map(|group| group.into_iter().filter(|action| action.label().is_some()).collect::<Vec<_>>())
                .filter(|group| !group.is_empty()).collect();
            if !groups.is_empty() {
                let more = style::icon_button(ui, "more", "More actions");
                more.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), "More actions"));
                egui::Popup::menu(&more).show(|ui| {
                    for (index, group) in groups.iter().enumerate() {
                        if index > 0 { ui.separator(); }
                        for action in group {
                            if ui.add_enabled(enabled && action.enabled(can_edit, can_alias), egui::Button::new(action.label().unwrap())).clicked() {
                                selected = Some(*action);
                                ui.close();
                            }
                        }
                    }
                });
            }
            if self.writing.is_some() { ui.spinner(); }
        });
        selected.and_then(|action| self.select_action(ui.ctx(), action))
    }

    fn load_alias(&mut self, ctx: &egui::Context) {
        self.alias_open = true;
        self.alias_names = None;
        self.editor = ProfileEditor { generation: self.editor.generation + 1, ..Default::default() };
        if self.offline { return; }
        self.editor.loading = true;
        let (tx, ctx, generation, session, user) = (self.tx.clone(), ctx.clone(), self.account_generation, self.session.clone().unwrap(), self.user.unwrap());
        let editor_generation = self.editor.generation;
        std::thread::spawn(move || {
            let url = "https://apis.roblox.com/user-profile-api/v1/user/profiles/get-profiles";
            let result = session.post(url, &serde_json::json!({"UserIds":[user],"Fields":["names.alias","names.displayName"]}))
                .and_then(|reply| crate::diagnostics::decode::<AliasProfiles>(reply, url))
                .and_then(|profiles| profiles.for_user(user));
            let _ = tx.send(Event::AliasNames(generation, editor_generation, result));
            ctx.request_repaint();
        });
    }

    fn save_alias(&mut self, ctx: &egui::Context) {
        self.editor.saving = true;
        self.editor.name_error = None;
        let (tx, ctx, session, generation, editor_generation, user, name) = (self.tx.clone(), ctx.clone(), self.session.clone().unwrap(), self.account_generation, self.editor.generation, self.user.unwrap(), self.editor.name_draft.clone());
        std::thread::spawn(move || {
            let url = "https://contacts.roblox.com/v1/user/tag";
            let result = session.post(url, &serde_json::json!({"targetUserId":user,"userTag":name}))
                .and_then(|reply| crate::diagnostics::decode::<AliasReply>(reply, url));
            let _ = tx.send(Event::AliasSaved(generation, editor_generation, result));
            ctx.request_repaint();
        });
    }

    fn show_alias(&mut self, ctx: &egui::Context) {
        if !self.alias_open { return; }
        egui::Modal::new(self.scroll_namespace.with("alias")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 64.0).clamp(200.0, 400.0));
            ui.label(style::bold("Customize name", 24.0));
            if let Some(name) = self.alias_names.as_ref().and_then(|names| names.display_name.as_deref()) {
                ui.label(format!("Set a nickname for {name}."));
            }
            ui.label("This nickname is only visible to you.");
            if self.editor.loading { ui.spinner(); }
            if let Some(error) = &self.editor.name_error { ui.colored_label(ui.visuals().error_fg_color, error); }
            if self.alias_names.is_none() && !self.editor.loading
                && ui.add_enabled(!self.offline, egui::Button::new("Retry names")).clicked() { self.load_alias(ctx); }
            ui.add_enabled_ui(self.alias_names.is_some() && !self.editor.saving, |ui| {
                let input = ui.add(egui::TextEdit::singleline(&mut self.editor.name_draft).id(self.scroll_namespace.with("alias-input")).hint_text("Nickname").char_limit(20).desired_width(f32::INFINITY));
                if input.changed() { self.editor.name_error = None; self.editor.name_valid = true; }
                ui.label(format!("{}/20", self.editor.name_draft.chars().count()));
                if ui.button("Clear").clicked() { self.editor.name_draft.clear(); self.editor.name_error = None; self.editor.name_valid = true; }
            });
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!self.editor.saving, egui::Button::new("Cancel")).clicked() { self.close_dialog(); }
                if ui.add_enabled(!self.offline && self.alias_names.is_some() && !self.editor.saving && self.editor.name_valid, egui::Button::new("Save").fill(style::BLUE)).clicked() { self.save_alias(ctx); }
                if self.editor.saving { ui.spinner(); }
            });
        });
    }

    fn load_bio(&mut self, ctx: &egui::Context) {
        self.editor = ProfileEditor { generation: self.editor.generation + 1, ..Default::default() };
        if self.offline { return; }
        self.editor.loading = true;
        let (tx, ctx, generation, session) = (self.tx.clone(), ctx.clone(), self.account_generation, self.session.clone().unwrap());
        let editor_generation = self.editor.generation;
        std::thread::spawn(move || {
            let result = session.get::<Identity>(&format!("https://users.roblox.com/v1/users/{}", session.profile.id)).and_then(|identity| {
                if identity.id != session.profile.id { return Err("Roblox returned a different account's profile.".into()); }
                Ok(identity)
            });
            let _ = tx.send(Event::Bio(generation, editor_generation, result));
            ctx.request_repaint();
        });
    }

    fn save_bio(&mut self, ctx: &egui::Context) {
        self.editor.saving = true;
        self.editor.error = None;
        self.action_notice = None;
        let description = self.editor.draft[..self.editor.draft.floor_char_boundary(1000)].to_owned();
        let (tx, ctx, generation, session) = (self.tx.clone(), ctx.clone(), self.account_generation, self.session.clone().unwrap());
        let editor_generation = self.editor.generation;
        std::thread::spawn(move || {
            #[derive(Deserialize)]
            struct Description { description: Option<String> }
            let url = "https://users.roblox.com/v1/description";
            let result = session.post(url, &serde_json::json!({"description":description}))
                .and_then(|reply| crate::diagnostics::decode::<Option<Description>>(reply, url))
                .map(|reply| reply.and_then(|reply| reply.description).unwrap_or(description));
            let _ = tx.send(Event::BioSaved(generation, editor_generation, result));
            ctx.request_repaint();
        });
    }

    fn name_changed(&mut self, ctx: &egui::Context) {
        self.editor.name_revision += 1;
        self.editor.name_due = None;
        self.editor.name_validating = false;
        self.editor.name_valid = false;
        self.editor.name_error = None;
        let count = self.editor.name_draft.chars().count();
        if count < 3 {
            self.editor.name_error = Some("Use at least 3 characters.".into());
            return;
        }
        if count > 20 {
            self.editor.name_error = Some("Use no more than 20 characters.".into());
            return;
        }
        self.editor.name_due = Some(Instant::now() + Duration::from_millis(500));
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    fn save_name(&mut self, ctx: &egui::Context) {
        self.editor.saving = true;
        self.editor.name_error = None;
        self.action_notice = None;
        let name = self.editor.name_draft.clone();
        let (tx, ctx, generation, session) = (self.tx.clone(), ctx.clone(), self.account_generation, self.session.clone().unwrap());
        let editor_generation = self.editor.generation;
        std::thread::spawn(move || {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct DisplayName { display_name: Option<String> }
            let url = format!("https://users.roblox.com/v1/users/{}/display-names", session.profile.id);
            let result = session.patch(&url, &serde_json::json!({"newDisplayName":name}))
                .and_then(|reply| crate::diagnostics::decode::<Option<DisplayName>>(reply, &url))
                .map(|reply| reply.and_then(|reply| reply.display_name).unwrap_or(name));
            let _ = tx.send(Event::NameSaved(generation, editor_generation, result));
            ctx.request_repaint();
        });
    }

    #[cfg(not(target_os = "android"))]
    fn load_username_access(&mut self, ctx: &egui::Context) {
        if self.offline || self.editor.username_loading { return; }
        self.editor.username_loading = true;
        self.action_notice = None;
        self.editor.username_error = None;
        self.editor.username_shortfall = None;
        self.editor.username_ready = false;
        let (tx, ctx, session, generation, editor_generation) = (self.tx.clone(), ctx.clone(), self.session.clone().unwrap(), self.account_generation, self.editor.generation);
        std::thread::spawn(move || {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Price { price_in_robux: Option<u64>, is_free_username_change: bool }
            #[derive(Deserialize)]
            struct Balance { robux: u64 }
            let result = (|| {
                let price: Price = session.get("https://auth.roblox.com/v1/username/change/price")?;
                if price.is_free_username_change { return Ok(0); }
                let price = price.price_in_robux.ok_or("Roblox did not provide a username change price.")?;
                let balance: Balance = session.get(&format!("https://economy.roblox.com/v1/users/{}/currency", session.profile.id))?;
                Ok(price.saturating_sub(balance.robux))
            })();
            let _ = tx.send(Event::UsernameAccess(generation, editor_generation, result));
            ctx.request_repaint();
        });
    }

    #[cfg(not(target_os = "android"))]
    pub fn resume_username(&mut self, ctx: &egui::Context, cookie: Result<zeroize::Zeroizing<String>>) {
        self.editor.generation += 1;
        self.editor.username_loading = true;
        self.editor.username_error = None;
        let (tx, ctx, session, generation, editor_generation) = (self.tx.clone(), ctx.clone(), self.session.clone().unwrap(), self.account_generation, self.editor.generation);
        std::thread::spawn(move || {
            let result = cookie.and_then(|cookie| session.resume_web_session(&cookie));
            let _ = tx.send(Event::UsernameResumed(generation, editor_generation, result));
            ctx.request_repaint();
        });
    }

    fn show_editor(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        ui.set_max_width(640.0);
        ui.label(style::bold(match self.tab {
            Tab::EditBio => "About", Tab::EditDisplayName => "Display Name", _ => "Edit Profile",
        }, 26.0));
        if self.editor.loading { ui.spinner(); }
        if self.tab == Tab::EditDisplayName {
            if let Some(error) = &self.editor.name_error { ui.colored_label(ui.visuals().error_fg_color, error); }
            let changed = ui.add_enabled(!self.editor.saving, egui::TextEdit::singleline(&mut self.editor.name_draft)
                .desired_width(f32::INFINITY).hint_text(self.session.as_ref().unwrap().display_name())).changed();
            let cleared = ui.add_enabled(!self.editor.saving && !self.editor.name_draft.is_empty(), egui::Button::new("Clear")).clicked();
            if cleared { self.editor.name_draft.clear(); }
            if changed || cleared { self.name_changed(ui.ctx()); }
            ui.label(format!("{}/20", self.editor.name_draft.chars().count()));
            if self.editor.name_due.is_some() || self.editor.name_validating || self.editor.saving { ui.spinner(); }
            if ui.add_enabled(!self.offline && !self.editor.saving && self.editor.name_valid, egui::Button::new("Save")).clicked() { self.save_name(ui.ctx()); }
            return None;
        }
        if let Some(error) = &self.editor.error { ui.colored_label(ui.visuals().error_fg_color, error); }
        if self.tab == Tab::EditProfile {
            if let Some(error) = &self.editor.username_error { ui.colored_label(ui.visuals().error_fg_color, error); }
            if self.editor.username_loading { ui.spinner(); }
            #[cfg(not(target_os = "android"))]
            if let Some(shortfall) = self.editor.username_shortfall {
                let modal = egui::Modal::new(ui.id().with("username-funds")).show(ui.ctx(), |ui| {
                    ui.label(style::bold("Insufficient Funds", 24.0));
                    ui.label(format!("You need {shortfall} more Robux to change your username."));
                    if ui.button("OK").clicked() { ui.close(); }
                });
                if modal.should_close() { self.editor.username_shortfall = None; }
            }
            ui.horizontal(|ui| {
                ui.label("Display Name");
                if ui.add_enabled(!self.editor.loading && !self.editor.username_loading, egui::Button::new(self.session.as_ref().unwrap().display_name())).clicked() {
                    self.editor.name_draft = self.session.as_ref().unwrap().display_name();
                    self.editor.name_revision += 1;
                    self.editor.name_due = None;
                    self.editor.name_validating = false;
                    self.editor.name_valid = true;
                    self.editor.name_error = None;
                    self.tab = Tab::EditDisplayName;
                }
            });
            ui.horizontal(|ui| {
                ui.label("Username");
                let response = ui.add_enabled(!self.offline && !self.editor.loading && !self.editor.username_loading && cfg!(not(target_os = "android")), egui::Button::new(self.session.as_ref().unwrap().username()));
                #[cfg(not(target_os = "android"))]
                if response.clicked() { self.load_username_access(ui.ctx()); }
                #[cfg(target_os = "android")]
                let _ = response;
            });
            #[cfg(not(target_os = "android"))]
            if ui.add_enabled(!self.offline && !self.editor.loading && !self.editor.username_loading, egui::Button::new("Edit Profile Picture")).clicked() {
                return Some(Action::EditPhoto);
            }
            if ui.add_enabled(self.editor.bio.is_some() && !self.editor.username_loading, egui::Button::new("About")).clicked() {
                self.editor.draft.clone_from(self.editor.bio.as_ref().unwrap());
                self.editor.error = None;
                self.tab = Tab::EditBio;
            }
            if let Some(bio) = &self.editor.bio { ui.label(bio); }
            if !self.editor.loading && self.editor.bio.is_none()
                && ui.add_enabled(!self.offline, egui::Button::new("Retry biography")).clicked() { self.load_bio(ui.ctx()); }
            return None;
        }
        self.editor.bio.as_ref()?;
        ui.label("Tell us about yourself.");
        let changed = ui.add_enabled(!self.editor.saving, egui::TextEdit::multiline(&mut self.editor.draft)
            .desired_width(f32::INFINITY).desired_rows(4).hint_text("Write about yourself")).changed();
        if changed { self.editor.error = None; }
        let counter = format!("{}/1000", self.editor.draft.len());
        match self.editor.draft.len() > 1000 {
            true => { ui.colored_label(ui.visuals().error_fg_color, counter); }
            false => { ui.label(counter); }
        }
        if ui.add_enabled(!self.offline && !self.editor.saving, egui::Button::new("Save")).clicked() { self.save_bio(ui.ctx()); }
        if self.editor.saving { ui.spinner(); }
        None
    }

    fn show_confirmation(&mut self, ctx: &egui::Context) {
        let Some(action) = self.confirm else { return; };
        let name = self.header.as_ref().map(|header| header.names.primary_name.as_str())
            .or_else(|| self.identity.as_ref().map(|identity| identity.display_name.as_str())).unwrap_or("this user");
        let mut confirmed = false;
        let mut canceled = false;
        let modal = egui::Modal::new(self.scroll_namespace.with("action-confirmation")).show(ctx, |ui| {
            ui.set_max_width(360.0);
            ui.label(style::bold(format!("Block {name}?"), 22.0));
            ui.horizontal(|ui| {
                confirmed = ui.button("Block").clicked();
                canceled = ui.button("Cancel").clicked();
            });
        });
        if confirmed {
            self.confirm = None;
            self.mutate(ctx, action);
            return;
        }
        if canceled || modal.should_close() { self.confirm = None; }
    }

    fn open_item(&mut self, ctx: &egui::Context, kind: ItemType, id: u64) {
        if let Some(item) = self.item.take() { self.item_history.push((item, self.item_visit)); }
        self.item = self.wearing.items.iter().find(|item| item.item_type == kind && item.id == id).cloned();
        self.item_revision += 1;
        self.item_loading = false;
        self.item_error = None;
        self.tab = Tab::Item(kind, id);
        if self.item.is_none() { self.load_item(ctx, kind, id); }
        self.item_visit = self.item_revision;
    }

    fn load_item(&mut self, ctx: &egui::Context, kind: ItemType, id: u64) {
        self.item_revision += 1;
        self.item_loading = !self.offline;
        self.item_error = None;
        self.load_item_favorite(ctx, kind, id, None);
        if self.offline { return; }
        let (tx, ctx, revision, session) = (self.tx.clone(), ctx.clone(), self.item_revision, self.session.clone());
        std::thread::spawn(move || {
            let result = wearing_items(session.as_deref(), &[ItemRef { asset_id: id, item_type: kind }])
                .and_then(|items| items.into_iter().find(|item| item.item_type == kind && item.id == id)
                    .map(Box::new).ok_or("This item is unavailable.".into()));
            let _ = tx.send(Event::Item(revision, result));
            ctx.request_repaint();
        });
    }

    fn load_item_favorite(&mut self, ctx: &egui::Context, kind: ItemType, id: u64, desired: Option<bool>) -> Option<Action> {
        if self.offline { return None; }
        let Some(session) = self.session.clone() else { return Some(Action::Login); };
        let favorite = self.item_favorites.entry((kind, id)).or_default();
        if favorite.loading { return None; }
        favorite.loading = true;
        favorite.writing = desired.is_some();
        favorite.error = None;
        let (tx, ctx, generation) = (self.tx.clone(), ctx.clone(), self.account_generation);
        std::thread::spawn(move || {
            let url = kind.favorite_url(session.profile.id, id);
            let result = match desired {
                Some(true) => session.post(&url, &serde_json::json!({})).map(|_| true),
                Some(false) => session.delete(&url).map(|_| false),
                None => session.get::<Option<serde_json::Value>>(&url).map(|response| response.is_some()),
            };
            let _ = tx.send(Event::ItemFavorite(generation, (kind, id), result));
            ctx.request_repaint();
        });
        None
    }

    fn load_wearing(&mut self, ctx: &egui::Context) {
        if self.offline { return; }
        if self.header_loading || self.body_loading { return; }
        self.wearing.revision += 1;
        let revision = self.wearing.revision;
        self.wearing.requested = true;
        self.wearing.loading = true;
        self.wearing.error = None;
        let mut seen = std::collections::HashSet::new();
        let references: Vec<_> = self.sections.currently_wearing.iter().chain(&self.sections.inventory)
            .flat_map(|section| section.assets.clone()).filter(|item| seen.insert((item.item_type, item.asset_id))).collect();
        let (tx, ctx, generation, session) = (self.tx.clone(), ctx.clone(), self.account_generation, self.session.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Event::Wearing(generation, revision, wearing_items(session.as_deref(), &references)));
            ctx.request_repaint();
        });
    }

    fn load_featured(&mut self, ctx: &egui::Context) {
        if self.offline { return; }
        if self.header_loading || self.body_loading { return; }
        self.featured_revision += 1;
        let revision = self.featured_revision;
        self.featured_requested = true;
        self.featured_loading = true;
        self.featured_error = None;
        let mut seen = std::collections::HashSet::new();
        let ids: Vec<_> = self.sections.experiences.iter().chain(&self.sections.favorite_experiences)
            .flat_map(|section| section.experiences.iter().map(|game| game.universe_id)).filter(|id| seen.insert(*id)).collect();
        let (tx, ctx, generation, session) = (self.tx.clone(), ctx.clone(), self.account_generation, self.session.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Event::Featured(generation, revision, catalog::experiences(&ids, session.as_deref())));
            ctx.request_repaint();
        });
    }

    fn request_item_images(&mut self, ctx: &egui::Context, keys: Vec<crate::avatar_api::ImageKey>) {
        if self.offline || self.item_images_loading > 0 { return; }
        let keys: Vec<_> = keys.into_iter().filter(|key| self.item_images_requested.insert(*key)).collect();
        if keys.is_empty() { return; }
        self.item_images_loading += 1;
        let (tx, ctx, generation) = (self.tx.clone(), ctx.clone(), self.account_generation);
        std::thread::spawn(move || {
            let _ = tx.send(Event::ItemImages(generation, crate::avatar_api::thumbnail_images(&keys, 420)));
            ctx.request_repaint();
        });
    }

    fn load_people(&mut self, ctx: &egui::Context, refresh: bool) {
        let (Some(session), Some(user), Tab::People(list)) = (self.session.clone(), self.user, self.tab) else { return; };
        if self.offline || self.people_loading { return; }
        if refresh {
            self.people_generation += 1;
            self.people_cursor = None;
            self.people_images_loading = 0;
        }
        self.people_loading = true;
        self.people_requested = true;
        self.people_error = None;
        let (tx, generation, cursor, ctx) = (self.tx.clone(), self.people_generation, self.people_cursor.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = connections_api::social_page(&session, user, list, cursor.as_deref());
            let _ = tx.send(Event::People(generation, cursor.is_some(), result));
            ctx.request_repaint();
        });
    }

    fn load_creations(&mut self, ctx: &egui::Context, refresh: bool) {
        let Some(user) = self.user else { return; };
        if self.creations_loading { return; }
        if refresh {
            self.creations_generation += 1;
            self.cursor = None;
        }
        if self.offline { return; }
        self.creations_loading = true;
        self.creations_requested = true;
        self.creations_error = None;
        let mut url = url::Url::parse(&format!("https://games.roblox.com/v2/users/{user}/games")).unwrap();
        url.query_pairs_mut().append_pair("accessFilter", "Public").append_pair("sortOrder", "Desc").append_pair("limit", "10");
        if let Some(cursor) = &self.cursor { url.query_pairs_mut().append_pair("cursor", cursor); }
        let creator = self.header.as_ref().map(|header| header.names.username.clone())
            .or_else(|| self.identity.as_ref().map(|identity| identity.name.clone())).unwrap_or_default();
        let (tx, ctx, generation, append) = (self.tx.clone(), ctx.clone(), self.creations_generation, self.cursor.is_some());
        std::thread::spawn(move || {
            let _ = tx.send(Event::Creations(generation, append, creator, public_json(url.as_str())));
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        if !self.offline && self.tab == Tab::EditDisplayName && self.editor.name_due.is_some_and(|due| Instant::now() >= due) {
            self.editor.name_due = None;
            self.editor.name_validating = true;
            let (tx, ctx, generation, session) = (self.tx.clone(), ctx.clone(), self.account_generation, self.session.clone().unwrap());
            let (editor_generation, revision, name) = (self.editor.generation, self.editor.name_revision, self.editor.name_draft.clone());
            std::thread::spawn(move || {
                let mut url = url::Url::parse(&format!("https://users.roblox.com/v1/users/{}/display-names/validate", session.profile.id)).unwrap();
                url.query_pairs_mut().append_pair("displayName", &name);
                let result = session.get::<serde_json::Value>(url.as_str()).map(|_| ());
                let _ = tx.send(Event::NameValidated(generation, editor_generation, revision, result));
                ctx.request_repaint();
            });
        }
        self.poll_cached(ctx);
        if !self.header_requested { self.load_header(ctx); }
    }

    pub fn poll_cached(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Identity(revision, names, result) => {
                    if revision != self.identity_revision { continue; }
                    self.loading = false;
                    match result {
                        Ok(identity) => {
                            let mut identity = *identity;
                            if let Some(current) = self.session.as_ref().map(|session| session.names())
                                && self.user == Some(current.id) {
                                if names.as_ref() != Some(&current) {
                                    identity.name.clone_from(&current.name);
                                    identity.display_name.clone_from(&current.display_name);
                                }
                                self.session.as_ref().unwrap().set_names(rustudio_account::Profile {
                                    id: current.id, name: identity.name.clone(), display_name: identity.display_name.clone(),
                                });
                                self.sync_session(self.session.clone());
                            }
                            self.identity = Some(identity);
                        }
                        Err(error) => self.errors.push(error),
                    }
                }
                Event::Header(generation, result) => {
                    if generation != self.account_generation { continue; }
                    self.header_loading = false;
                    match result {
                        Ok(platform) => {
                            self.merge_platform(*platform, true);
                            if self.header.is_none() { self.header_error = Some("Profile information is unavailable.".into()); }
                        }
                        Err(error) => { self.header_error = Some(error); self.platform_failed = true; }
                    }
                }
                Event::Supplement(generation, result) => {
                    if generation != self.account_generation { continue; }
                    self.body_loading = false;
                    match result {
                        Ok(platform) => self.merge_platform(*platform, false),
                        Err(error) => self.body_error = Some(error),
                    }
                }
                Event::Bio(generation, editor_generation, result) => {
                    if generation != self.account_generation || editor_generation != self.editor.generation { continue; }
                    self.editor.loading = false;
                    match result {
                        Ok(identity) => {
                            self.session.as_ref().unwrap().set_names(rustudio_account::Profile {
                                id: identity.id, name: identity.name, display_name: identity.display_name,
                            });
                            self.editor.bio = Some(identity.description);
                        }
                        Err(error) => self.editor.error = Some(error),
                    }
                }
                Event::BioSaved(generation, editor_generation, result) => {
                    if generation != self.account_generation || editor_generation != self.editor.generation { continue; }
                    self.editor.saving = false;
                    match result {
                        Ok(description) => {
                            self.load_header(ctx);
                            self.editor.bio = Some(description);
                            self.editor.draft.clear();
                            self.editor.error = None;
                            self.tab = Tab::EditProfile;
                            self.action_notice = Some("Profile updated.".into());
                        }
                        Err(error) => self.editor.error = Some(error),
                    }
                }
                Event::NameValidated(generation, editor_generation, revision, result) => {
                    if generation != self.account_generation || editor_generation != self.editor.generation || revision != self.editor.name_revision { continue; }
                    self.editor.name_validating = false;
                    self.editor.name_valid = result.is_ok();
                    self.editor.name_error = result.err();
                }
                Event::AliasNames(generation, editor_generation, result) => {
                    if generation != self.account_generation || editor_generation != self.editor.generation || !self.alias_open { continue; }
                    self.editor.loading = false;
                    match result {
                        Ok(names) => {
                            self.editor.name_draft = names.alias.clone().unwrap_or_default();
                            self.alias_names = Some(names);
                            self.editor.name_valid = true;
                        }
                        Err(error) => self.editor.name_error = Some(error),
                    }
                }
                Event::AliasSaved(generation, editor_generation, result) => {
                    if generation != self.account_generation || editor_generation != self.editor.generation || !self.alias_open { continue; }
                    self.editor.saving = false;
                    let result = result.and_then(|reply| {
                        self.editor.name_valid = matches!(reply.status, AliasStatus::Success);
                        reply.accepted()
                    });
                    match result {
                        Ok(()) => {
                            self.alias_open = false;
                            self.alias_names = None;
                            self.editor.name_draft.clear();
                            self.load_header(ctx);
                            self.alias_changed = true;
                            self.action_notice = Some("Nickname updated.".into());
                        }
                        Err(error) => self.editor.name_error = Some(error),
                    }
                }
                Event::NameSaved(generation, editor_generation, result) => {
                    if generation != self.account_generation || editor_generation != self.editor.generation { continue; }
                    self.editor.saving = false;
                    match result {
                        Ok(name) => {
                            self.session.as_ref().unwrap().set_display_name(&name);
                            if let Some(identity) = &mut self.identity { identity.display_name.clone_from(&name); }
                            let bio = self.editor.bio.take();
                            let bio_error = self.editor.error.take();
                            self.load_header(ctx);
                            self.editor.bio = bio;
                            self.editor.error = bio_error;
                            self.editor.name_draft.clear();
                            self.editor.name_error = None;
                            self.tab = Tab::EditProfile;
                            self.action_notice = Some("Display name updated.".into());
                        }
                        Err(error) => self.editor.name_error = Some(error),
                    }
                }
                #[cfg(not(target_os = "android"))]
                Event::UsernameAccess(generation, editor_generation, result) => {
                    if generation != self.account_generation || editor_generation != self.editor.generation || self.tab != Tab::EditProfile { continue; }
                    self.editor.username_loading = false;
                    match result {
                        Ok(0) => self.editor.username_ready = true,
                        Ok(shortfall) => self.editor.username_shortfall = Some(shortfall),
                        Err(error) => self.editor.username_error = Some(error),
                    }
                }
                #[cfg(not(target_os = "android"))]
                Event::UsernameResumed(generation, editor_generation, result) => {
                    if generation != self.account_generation || editor_generation != self.editor.generation { continue; }
                    self.editor.username_loading = false;
                    match result {
                        Ok(names) => {
                            let changed = self.session.as_ref().unwrap().username() != names.name;
                            if let Some(identity) = &mut self.identity {
                                identity.name.clone_from(&names.name);
                                identity.display_name.clone_from(&names.display_name);
                            }
                            if let Some(header) = &mut self.header {
                                header.names.username.clone_from(&names.name);
                                header.names.primary_name.clone_from(&names.display_name);
                            }
                            self.session.as_ref().unwrap().set_names(names);
                            if self.tab == Tab::EditProfile {
                                let editor = std::mem::take(&mut self.editor);
                                self.load_header(ctx);
                                self.editor = editor;
                                self.tab = Tab::EditProfile;
                            }
                            if changed { self.action_notice = Some("Username updated.".into()); }
                        }
                        Err(error) => self.editor.username_error = Some(error),
                    }
                }
                Event::Mutation(generation, action, result) => {
                    if generation != self.account_generation { continue; }
                    self.writing = None;
                    match result {
                        Ok(()) => {
                            self.reset_people();
                            self.load_header(ctx);
                            self.action_notice = Some(action.notice().into());
                        }
                        Err(error) => self.action_error = Some(error),
                    }
                }
                Event::Item(revision, result) => {
                    if revision != self.item_revision { continue; }
                    self.item_loading = false;
                    match result {
                        Ok(item) => self.item = Some(*item),
                        Err(error) => self.item_error = Some(error),
                    }
                }
                Event::ItemFavorite(generation, key, result) => {
                    if generation != self.account_generation { continue; }
                    let favorite = self.item_favorites.get_mut(&key).unwrap();
                    favorite.loading = false;
                    let wrote = std::mem::take(&mut favorite.writing);
                    match result {
                        Ok(value) => {
                            let previous = favorite.value.replace(value);
                            if !wrote || previous == Some(value) { continue; }
                            for item in self.item.iter_mut().chain(self.wearing.items.iter_mut())
                                .chain(self.item_history.iter_mut().map(|(item, _)| item)) {
                                if (item.item_type, item.id) != key { continue; }
                                if let Some(count) = &mut item.favorite_count {
                                    *count = match value { true => count.saturating_add(1), false => count.saturating_sub(1) };
                                }
                            }
                        }
                        Err(error) => favorite.error = Some(error),
                    }
                }
                Event::Wearing(generation, revision, result) => {
                    if generation != self.account_generation || revision != self.wearing.revision { continue; }
                    self.wearing.loading = false;
                    match result {
                        Ok(items) => self.wearing.items = items,
                        Err(error) => self.wearing.error = Some(error),
                    }
                }
                Event::Featured(generation, revision, result) => {
                    if generation != self.account_generation || revision != self.featured_revision { continue; }
                    self.featured_loading = false;
                    match result {
                        Ok(games) => self.featured.games = games,
                        Err(error) => self.featured_error = Some(error),
                    }
                }
                Event::ItemImages(generation, result) => {
                    if generation != self.account_generation { continue; }
                    self.item_images_loading -= 1;
                    match result {
                        Ok(images) => for (key, image) in images {
                            self.item_images.insert(key, ctx.load_texture(format!("profile-item-{key:?}"), image, Default::default()));
                        },
                        Err(error) => self.item_images_error = Some(error),
                    }
                }
                Event::Portrait(revision, image) => {
                    if revision != self.identity_revision { continue; }
                    self.portrait_loading = false;
                    if let Some(image) = image { self.portrait = Some(ctx.load_texture("profile-portrait", image, Default::default())); }
                }
                Event::Creations(generation, append, creator, result) => {
                    if generation != self.creations_generation { continue; }
                    self.creations_loading = false;
                    match result {
                        Ok(page) => {
                            if !append { self.creations = catalog::Feed::new(self.offline); }
                            self.cursor = page.next_page_cursor.filter(|cursor| !cursor.is_empty());
                            for game in page.data {
                                let Some(place) = game.root_place else { continue; };
                                if self.creations.games.iter().any(|existing| existing.universe_id == game.id) { continue; }
                                self.creations.games.push(catalog::Experience {
                                    universe_id: game.id, place_id: place.id, name: game.name,
                                    creator: creator.clone(), description: game.description,
                                    playing: None, rating: None, genre: String::new(),
                                });
                            }
                        }
                        Err(error) => self.creations_error = Some(error),
                    }
                }
                Event::People(generation, append, result) => {
                    if generation != self.people_generation { continue; }
                    self.people_loading = false;
                    match result {
                        Ok(page) => {
                            if !append { self.people.clear(); }
                            self.people_error = None;
                            self.people_cursor = page.next_page_cursor.filter(|cursor| !cursor.is_empty());
                            let mut ids = Vec::new();
                            for person in page.data {
                                if self.people.iter().any(|existing| existing.id == person.id) { continue; }
                                if !self.people_textures.contains_key(&person.id) { ids.push(person.id); }
                                self.people.push(person);
                            }
                            if !ids.is_empty() && !self.offline {
                                self.people_images_loading += 1;
                                let (tx, ctx) = (self.tx.clone(), ctx.clone());
                                std::thread::spawn(move || {
                                    let _ = tx.send(Event::PeopleImages(generation, connections_api::headshots(&ids, 150)));
                                    ctx.request_repaint();
                                });
                            }
                        }
                        Err(error) => self.people_error = Some(error),
                    }
                }
                Event::PeopleImages(generation, images) => {
                    if generation != self.people_generation { continue; }
                    self.people_images_loading -= 1;
                    for (id, image) in images {
                        self.people_textures.insert(id, ctx.load_texture(format!("profile-person-{id}"), image, Default::default()));
                    }
                }
            }
        }
        if self.platform_refresh && !self.header_loading && !self.body_loading {
            self.platform_refresh = false;
            if !self.platform_failed && self.body_error.is_none() {
                let received = self.platform_received.concat();
                if !received.contains(&Component::UserProfileHeader) {
                    self.header = None;
                    self.header_error = Some("Profile information is unavailable.".into());
                }
                if !received.contains(&Component::About) { self.sections.about = None; }
                if !received.contains(&Component::Actions) { self.sections.actions = None; }
                if !received.contains(&Component::CurrentlyWearing) { self.sections.currently_wearing = None; }
                if !received.contains(&Component::Inventory) { self.sections.inventory = None; }
                if self.sections.currently_wearing.is_none() && self.sections.inventory.is_none() {
                    self.wearing = Wearing { revision: self.wearing.revision + 1, ..Default::default() };
                }
                if !received.contains(&Component::Experiences) { self.sections.experiences = None; }
                if !received.contains(&Component::FavoriteExperiences) { self.sections.favorite_experiences = None; }
                if self.sections.experiences.is_none() && self.sections.favorite_experiences.is_none() {
                    self.featured_revision += 1;
                    self.featured = catalog::Feed::new(self.offline);
                }
            }
        }
        self.creations.poll(ctx);
        self.featured.poll(ctx);
    }

    fn show_people(&mut self, ui: &mut egui::Ui, list: SocialList) -> Option<Action> {
        ui.label(style::bold(list.label(), 22.0));
        if self.session.is_none() {
            ui.label(format!("Log in to view {}.", list.label().to_lowercase()));
            return ui.button("Log In").clicked().then_some(Action::Login);
        }
        if !self.people_requested { self.load_people(ui.ctx(), false); }
        if let Some(error) = &self.people_error {
            ui.colored_label(ui.visuals().error_fg_color, error);
            if ui.add_enabled(!self.offline, egui::Button::new("Retry")).clicked() { self.load_people(ui.ctx(), false); }
        }
        let mut action = None;
        for person in &self.people {
            egui::Frame::new().fill(style::colors(ui.ctx()).surface).corner_radius(8).inner_margin(12).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (rect, response) = ui.allocate_exact_size(Vec2::splat(64.0), egui::Sense::click());
                    ui.painter().circle_filled(rect.center(), 32.0, style::colors(ui.ctx()).hover);
                    if let Some(texture) = self.people_textures.get(&person.id) {
                        egui::Image::new(texture).corner_radius(32).paint_at(ui, rect);
                    }
                    if !self.people_textures.contains_key(&person.id) {
                        style::icon(ui.painter(), rect.shrink(16.0), "avatar", style::colors(ui.ctx()).muted);
                    }
                    if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { action = Some(Action::Profile(person.id)); }
                    ui.vertical(|ui| {
                        if ui.add(egui::Button::new(style::bold(&person.display_name, 18.0)).frame(false)).clicked() { action = Some(Action::Profile(person.id)); }
                        ui.label(RichText::new(format!("@{}", person.name)).color(style::colors(ui.ctx()).muted));
                    });
                });
            });
        }
        if self.people_loading { ui.spinner(); }
        if self.people_requested && self.people.is_empty() && !self.people_loading && self.people_error.is_none() {
            ui.label(match list {
                SocialList::Connections => "No connections.",
                SocialList::Followers => "No followers.",
                SocialList::Following => "Not following anyone.",
            });
        }
        if self.people_cursor.is_some()
            && ui.add_enabled(!self.people_loading && !self.offline, egui::Button::new("Load more")).clicked() {
            self.load_people(ui.ctx(), false);
        }
        action
    }

    fn show_header(&mut self, ui: &mut egui::Ui, session: Option<&Arc<RobloxSession>>) -> Option<Action> {
        let mut action = None;
        let mut social = None;
        let (user, display_name, username, verified) = match (&self.header, &self.identity) {
            (Some(header), _) => (header.user_id, &header.names.primary_name, &header.names.username, header.is_verified),
            (None, Some(identity)) => (identity.id, &identity.display_name, &identity.name, identity.has_verified_badge),
            _ => return action,
        };
        let unavailable = self.identity.as_ref().is_some_and(|identity| identity.is_banned);
        ui.horizontal_wrapped(|ui| {
            let size = ui.available_width().min(160.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), size / 2.0, style::colors(ui.ctx()).surface);
            if let Some(portrait) = &self.portrait {
                egui::Image::new(portrait).corner_radius((size / 2.0) as u8).paint_at(ui, rect);
            }
            ui.vertical(|ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(style::bold(display_name, 32.0));
                    if verified {
                        let (rect, response) = ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::hover());
                        style::icon(ui.painter(), rect, "verified", style::BLUE);
                        response.on_hover_text("Verified");
                    }
                });
                ui.label(RichText::new(format!("@{username}")).color(style::colors(ui.ctx()).muted));
                if unavailable { ui.label("Account unavailable"); return; }
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    for list in SocialList::ALL {
                        let (count, enabled) = self.header.as_ref().map(|header| header.counts.row(list))
                            .map_or(("—".into(), false), |(count, enabled)| (count.to_string(), enabled));
                        if ui.add_enabled(enabled, egui::Button::new(format!("{count} {}", list.label())).frame(false)).clicked() { social = Some(list); }
                    }
                });
                ui.add_space(8.0);
                let label = match session.is_some_and(|session| session.profile.id == user) {
                    true => "Edit Avatar", false => "View Avatar",
                };
                let in_actions = self.tab == Tab::About && self.component_ordering.contains(&Component::Actions)
                    && self.sections.actions.as_ref().is_some_and(|actions| actions.buttons.iter().any(|button|
                        button.action == ProfileAction::EditAvatar || (button.action == ProfileAction::EditAppearance && button.sub_actions.as_ref().is_some_and(|actions| actions.contains(&ProfileAction::EditAvatar)))));
                if (label != "Edit Avatar" || !in_actions) && ui.button(label).clicked() { action = Some(Action::Avatar(user)); }
            });
        });
        if let Some(list) = social { self.open_social(list); }
        action
    }

    fn show_about(&self, ui: &mut egui::Ui) {
        let about = self.sections.about.as_ref().unwrap();
        ui.label(style::bold(about.name.as_ref().map(|name| format!("About {name}")).unwrap_or_else(|| "About".into()), 22.0));
        ui.label(about.description.as_deref().filter(|description| !description.is_empty()).unwrap_or("No bio yet."));
        ui.add_space(24.0);
        ui.label(style::bold("Social Links", 22.0));
        if let Some(links) = &about.social_links {
            ui.horizontal_wrapped(|ui| {
                for (key, label) in [("facebook", "Facebook"), ("x", "X"), ("youtube", "YouTube"), ("twitch", "Twitch"), ("guilded", "Guilded")] {
                    if let Some(target) = links.get(key).and_then(|link| link.target.as_deref()) {
                        ui.label(format!("{label}: {target}"));
                    }
                }
            });
        }
        if about.social_links.is_none() { ui.label("No social links."); }
        ui.add_space(24.0);
        ui.label(style::bold("Previous Names", 22.0));
        ui.label(about.name_history.as_ref().filter(|names| !names.is_empty()).map(|names| names.join(", ")).unwrap_or_else(|| "No previous names.".into()));
        if let Some(year) = about.join_date_time.as_deref().and_then(|date| date.get(..4))
            .filter(|year| year.bytes().all(|digit| digit.is_ascii_digit())) {
            ui.add_space(24.0);
            ui.label(style::bold("Statistics", 22.0));
            ui.label(format!("Joined in {year}"));
        }
    }

    fn show_item(&mut self, ui: &mut egui::Ui, kind: ItemType, id: u64) -> Option<Action> {
        if self.offline { ui.label("You're offline."); }
        if self.item_loading { ui.spinner(); }
        if let Some(error) = &self.item_error {
            ui.colored_label(ui.visuals().error_fg_color, error);
            if ui.add_enabled(!self.offline && !self.item_loading && !self.item_favorites.get(&(kind, id)).is_some_and(|favorite| favorite.writing), egui::Button::new("Retry item")).clicked() { self.load_item(ui.ctx(), kind, id); }
        }
        if self.session.is_some() && !self.item_favorites.contains_key(&(kind, id)) {
            self.load_item_favorite(ui.ctx(), kind, id, None);
        }
        let favorite = self.item_favorites.get(&(kind, id));
        let favorite_value = favorite.and_then(|favorite| favorite.value);
        let favorite_loading = favorite.is_some_and(|favorite| favorite.loading);
        let mut favorite_selected = false;
        let mut favorite_retry = false;
        let Some(item) = &self.item else { return None; };
        let mut action = None;
        let mut selected = None;
        let mut images = vec![item.image_key()];
        let width = ui.available_width();
        let wide = width >= 720.0;
        let preview = width.min(420.0);
        let layout = match wide { true => egui::Layout::left_to_right(egui::Align::TOP), false => egui::Layout::top_down(egui::Align::LEFT) };
        ui.with_layout(layout, |ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(preview), egui::Sense::hover());
            let unavailable = self.item_images_requested.contains(&item.image_key()) && self.item_images_loading == 0 && !self.item_images.contains_key(&item.image_key());
            crate::artwork(ui, rect, self.item_images.get(&item.image_key()), unavailable);
            ui.add_space(24.0);
            ui.vertical(|ui| {
                ui.set_width(match wide { true => (width - preview - 24.0).max(0.0), false => width });
                ui.label(style::bold(&item.name, 28.0));
                if let Some(creator) = &item.creator_name {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("By");
                        match (item.creator_type.as_deref(), item.creator_target_id) {
                            (Some("User"), Some(user)) => if ui.link(creator).clicked() { action = Some(Action::Profile(user)); },
                            _ => { ui.label(creator); }
                        }
                    });
                }
                ui.add_space(16.0);
                ui.label(style::bold(item.price_label(), 22.0));
                ui.horizontal_wrapped(|ui| {
                    let label = match favorite_value { Some(true) => "Favorited", _ => "Favorite" };
                    favorite_selected = ui.add_enabled(!self.offline && !self.item_loading && !favorite_loading
                        && (self.session.is_none() || favorite_value.is_some()), egui::Button::new(label)).clicked();
                    if let Some(count) = item.favorite_count { ui.label(format!("{count} Favorites")); }
                    if favorite_loading { ui.spinner(); }
                });
                if let Some(error) = favorite.and_then(|favorite| favorite.error.as_deref()) {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                    favorite_retry = ui.add_enabled(!self.offline && !favorite_loading, egui::Button::new("Retry favorite")).clicked();
                }
                ui.add_space(24.0);
                ui.label(style::bold("Description", 18.0));
                ui.label(match item.description.as_deref() {
                    Some("") => "No description.", Some(description) => description, None => "Description unavailable.",
                });
            });
        });
        if item.bundled_items.iter().any(|part| !matches!(part.kind, BundleItemType::Other)) {
            ui.add_space(24.0);
            ui.label(style::bold("Included Items", 22.0));
            for part in &item.bundled_items {
                let (kind, key) = match part.kind {
                    BundleItemType::Asset => (ItemType::Asset, crate::avatar_api::ImageKey::Asset(part.id)),
                    BundleItemType::Bundle => (ItemType::Bundle, crate::avatar_api::ImageKey::Bundle(part.id)),
                    BundleItemType::Other => continue,
                };
                images.push(key);
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(72.0), egui::Sense::hover());
                    let unavailable = self.item_images_requested.contains(&key) && self.item_images_loading == 0 && !self.item_images.contains_key(&key);
                    crate::artwork(ui, rect, self.item_images.get(&key), unavailable);
                    if ui.add(egui::Button::new(&part.name).wrap()).clicked() { selected = Some((kind, part.id)); }
                });
            }
        }
        if let Some(error) = &self.item_images_error { ui.colored_label(ui.visuals().error_fg_color, error); }
        let missing = images.iter().any(|key| self.item_images_requested.contains(key) && !self.item_images.contains_key(key));
        if missing && self.item_images_loading == 0 && ui.add_enabled(!self.offline, egui::Button::new("Retry images")).clicked() {
            for key in &images { if !self.item_images.contains_key(key) { self.item_images_requested.remove(key); } }
            self.item_images_error = None;
        }
        self.request_item_images(ui.ctx(), images);
        if favorite_selected { action = self.load_item_favorite(ui.ctx(), kind, id, favorite_value.map(|value| !value)); }
        if favorite_retry { self.load_item_favorite(ui.ctx(), kind, id, None); }
        if let Some((kind, id)) = selected { self.open_item(ui.ctx(), kind, id); }
        action
    }

    fn show_wearing(&mut self, ui: &mut egui::Ui, component: Component) -> Option<Action> {
        if !self.wearing.requested { self.load_wearing(ui.ctx()); }
        let mut action = None;
        ui.horizontal(|ui| {
            ui.label(style::bold(match component { Component::Inventory => "Inventory", _ => "Currently Wearing" }, 22.0));
            if component == Component::Inventory && ui.add_enabled(!self.offline && !self.header_loading && !self.body_loading && self.writing.is_none() && ProfileAction::ViewInventory.enabled(false, false), egui::Button::new("View All")).clicked() {
                action = self.select_action(ui.ctx(), ProfileAction::ViewInventory);
            }
        });
        if self.wearing.loading { ui.spinner(); }
        if let Some(error) = &self.wearing.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
            if ui.add_enabled(!self.offline, egui::Button::new("Retry items")).clicked() { self.load_wearing(ui.ctx()); }
        }
        let references = match component {
            Component::Inventory => &self.sections.inventory.as_ref().unwrap().assets,
            _ => &self.sections.currently_wearing.as_ref().unwrap().assets,
        };
        let items: Vec<_> = match component {
            Component::Inventory => references.iter().filter_map(|reference| self.wearing.items.iter()
                .find(|item| (item.item_type, item.id) == (reference.item_type, reference.asset_id))).collect(),
            _ => self.wearing.items.iter().filter(|item| references.iter()
                .any(|reference| (item.item_type, item.id) == (reference.item_type, reference.asset_id))).collect(),
        };
        let empty = items.is_empty();
        let images = items.iter().map(|item| item.image_key()).collect();
        let mut selected = None;
        egui::ScrollArea::horizontal().id_salt(self.scroll_namespace.with(component)).show(ui, |ui| {
            ui.horizontal(|ui| {
                for item in &items {
                    let (rect, response) = ui.allocate_exact_size(Vec2::new(150.0, 234.0), egui::Sense::click());
                    let cover = egui::Rect::from_min_size(rect.min, Vec2::splat(150.0));
                    let unavailable = self.item_images_requested.contains(&item.image_key()) && self.item_images_loading == 0 && !self.item_images.contains_key(&item.image_key());
                    crate::artwork(ui, cover, self.item_images.get(&item.image_key()), unavailable);
                    let painter = ui.painter().with_clip_rect(rect);
                    let mut name = egui::text::LayoutJob::simple(item.name.clone(), egui::FontId::proportional(16.0), style::colors(ui.ctx()).text, 150.0);
                    name.wrap.max_rows = 2;
                    name.wrap.break_anywhere = false;
                    let galley = painter.layout_job(name);
                    painter.galley(cover.left_bottom() + Vec2::new(0.0, 8.0), galley, style::colors(ui.ctx()).text);
                    let price = item.price_label();
                    painter.text(rect.left_bottom() - Vec2::new(0.0, 8.0), egui::Align2::LEFT_BOTTOM, price, egui::FontId::proportional(16.0), style::colors(ui.ctx()).muted);
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &item.name));
                    if response.hovered() || response.has_focus() {
                        painter.rect_stroke(rect, 8.0, ui.visuals().selection.stroke, egui::StrokeKind::Inside);
                    }
                    if response.clicked() { selected = Some((item.item_type, item.id)); }
                    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(match unavailable {
                        true => format!("{}\nImage unavailable", item.name), false => item.name.clone(),
                    });
                }
            });
        });
        self.request_item_images(ui.ctx(), images);
        if let Some((kind, id)) = selected { self.open_item(ui.ctx(), kind, id); }
        if let Some(error) = &self.item_images_error { ui.colored_label(ui.visuals().error_fg_color, error); }
        if self.item_images_loading > 0 { ui.spinner(); }
        let missing_image = self.item_images_requested.iter().any(|key| !self.item_images.contains_key(key));
        if self.item_images_loading == 0 && missing_image && ui.add_enabled(!self.offline, egui::Button::new("Retry images")).clicked() {
            self.item_images_requested.retain(|key| self.item_images.contains_key(key));
            self.item_images_error = None;
        }
        if self.wearing.requested && !self.wearing.loading && self.wearing.error.is_none() && empty {
            ui.label("Items unavailable.");
            if ui.add_enabled(!self.offline, egui::Button::new("Retry items")).clicked() { self.load_wearing(ui.ctx()); }
        }
        action
    }

    fn show_featured(&mut self, ui: &mut egui::Ui, component: Component) -> Option<Action> {
        if !self.featured_requested { self.load_featured(ui.ctx()); }
        let mut action = None;
        ui.horizontal(|ui| {
            ui.label(style::bold(match component { Component::FavoriteExperiences => "Favorites", _ => "Experiences" }, 22.0));
            let enabled = component != Component::FavoriteExperiences || (!self.offline && !self.header_loading && !self.body_loading
                && self.writing.is_none() && ProfileAction::ViewFavorites.enabled(false, false));
            if ui.add_enabled(enabled, egui::Button::new("View All")).clicked() {
                if component == Component::FavoriteExperiences { action = self.select_action(ui.ctx(), ProfileAction::ViewFavorites); }
                if component == Component::Experiences { self.tab = Tab::Creations; }
            }
        });
        let references = match component {
            Component::FavoriteExperiences => &self.sections.favorite_experiences.as_ref().unwrap().experiences,
            _ => &self.sections.experiences.as_ref().unwrap().experiences,
        };
        let games: Vec<_> = references.iter().filter_map(|reference| self.featured.games.iter()
            .find(|game| game.universe_id == reference.universe_id).cloned()).collect();
        if self.featured_loading { ui.spinner(); }
        if self.featured_requested && !self.featured_loading && self.featured_error.is_none() && games.is_empty() {
            let empty = references.is_empty();
            ui.label(match empty { true => "No experiences to display.", false => "Experiences unavailable." });
            if !empty && ui.add_enabled(!self.offline, egui::Button::new("Retry experiences")).clicked() { self.load_featured(ui.ctx()); }
        }
        if let Some(error) = &self.featured_error {
            ui.colored_label(ui.visuals().error_fg_color, error);
            if ui.add_enabled(!self.offline, egui::Button::new("Retry experiences")).clicked() { self.load_featured(ui.ctx()); }
        }
        egui::ScrollArea::horizontal().id_salt(self.scroll_namespace.with(component)).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                for game in &games {
                    let response = crate::game_card(ui, game, self.featured.textures.get(&game.universe_id), self.featured.image_unavailable(game.universe_id), 180.0);
                    if ui.is_rect_visible(response.rect) { self.featured.want_image(game.universe_id); }
                    if response.clicked() { action = Some(Action::Experience(game.universe_id)); }
                }
            });
        });
        self.featured.fetch_images(ui.ctx());
        for error in &self.featured.errors { ui.colored_label(ui.visuals().error_fg_color, error); }
        action
    }

    fn show_creations(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let mut action = None;
        ui.label(style::bold("Creations", 22.0));
        if !self.creations_requested { self.load_creations(ui.ctx(), false); }
        if let Some(error) = &self.creations_error {
            ui.colored_label(ui.visuals().error_fg_color, error);
            if ui.button("Retry").clicked() { self.load_creations(ui.ctx(), false); }
        }
        if self.creations_requested && self.creations.games.is_empty() && !self.creations_loading && self.creations_error.is_none() {
            ui.label("No public experiences.");
        }
        let columns = ((ui.available_width() + 16.0) / 196.0).floor().max(1.0) as usize;
        let width = (ui.available_width() - 16.0 * (columns - 1) as f32) / columns as f32;
        egui::Grid::new("profile-creations").spacing([16.0, 20.0]).show(ui, |ui| {
            for index in 0..self.creations.games.len() {
                let game = self.creations.games[index].clone();
                let unavailable = self.creations.image_unavailable(game.universe_id);
                let response = crate::game_card(ui, &game, self.creations.textures.get(&game.universe_id), unavailable, width);
                if ui.is_rect_visible(response.rect) { self.creations.want_image(game.universe_id); }
                if response.clicked() { action = Some(Action::Experience(game.universe_id)); }
                if (index + 1) % columns == 0 { ui.end_row(); }
            }
        });
        if self.creations_loading { ui.spinner(); }
        if self.cursor.is_some() && ui.add_enabled(!self.creations_loading, egui::Button::new("Load more")).clicked() {
            self.load_creations(ui.ctx(), false);
        }
        self.creations.fetch_images(ui.ctx());
        action
    }

    pub fn show(&mut self, ui: &mut egui::Ui, session: Option<&Arc<RobloxSession>>) -> Option<Action> {
        let mut action = None;
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.editor.saving, egui::Button::new("‹ Back")).clicked() { action = Some(Action::Back); }
            if ui.add_enabled(!self.offline && !self.loading && !self.portrait_loading && !self.header_loading && !self.body_loading && !self.people_loading && !self.editor.username_loading && !self.creations_loading && !self.item_loading && !self.item_favorites.values().any(|favorite| favorite.writing) && !self.editor.loading && !self.editor.saving && !matches!(self.tab, Tab::EditBio | Tab::EditDisplayName) && self.writing.is_none(), egui::Button::new("Refresh")).clicked() {
                match self.tab {
                    Tab::EditProfile => self.load_bio(ui.ctx()),
                    Tab::Item(kind, id) => self.load_item(ui.ctx(), kind, id),
                    Tab::People(_) if self.session.is_none() => self.load_header(ui.ctx()),
                    Tab::People(_) => self.load_people(ui.ctx(), true),
                    Tab::About => { self.load_header(ui.ctx()); self.load_identity(ui.ctx()); }
                    Tab::AboutDetails => self.load_header(ui.ctx()),
                    Tab::Creations => self.load_creations(ui.ctx(), true),
                    _ => {},
                }
            }
            if self.loading || self.portrait_loading || self.header_loading || self.body_loading { ui.spinner(); }
        });
        ui.add_space(20.0);
        if let Tab::Item(kind, id) = self.tab { return self.show_item(ui, kind, id).or(action); }
        if self.offline { ui.label("You're offline."); }
        for error in &self.errors { ui.colored_label(ui.visuals().error_fg_color, error); }
        if let Some(error) = &self.header_error {
            ui.colored_label(ui.visuals().error_fg_color, error);
            if ui.add_enabled(!self.offline && self.writing.is_none() && !self.editor.saving && !matches!(self.tab, Tab::EditBio | Tab::EditDisplayName), egui::Button::new("Retry profile")).clicked() { self.load_header(ui.ctx()); }
        }
        if let Some(error) = &self.body_error {
            ui.colored_label(ui.visuals().error_fg_color, error);
            if ui.add_enabled(!self.offline && self.writing.is_none() && !self.editor.saving, egui::Button::new("Retry details")).clicked() { self.retry_details(ui.ctx()); }
        }
        if let Some(notice) = &self.action_notice { ui.label(notice); }
        if let Some(error) = &self.action_error { ui.colored_label(ui.visuals().error_fg_color, error); }
        if self.identity.as_ref().is_some_and(|identity| identity.is_banned) {
            return self.show_header(ui, session).or(action);
        }
        if matches!(self.tab, Tab::EditProfile | Tab::EditBio | Tab::EditDisplayName) {
            let editor_action = self.show_editor(ui);
            if editor_action.is_some() { return editor_action; }
            #[cfg(not(target_os = "android"))]
            if self.tab == Tab::EditProfile && self.editor.username_ready && action.is_none() {
                self.editor.username_ready = false;
                return Some(Action::Username);
            }
            return action;
        }
        if self.tab == Tab::AboutDetails {
            if self.sections.about.is_some() { self.show_about(ui); }
            if !self.header_loading && !self.body_loading && self.sections.about.is_none() { ui.label("About information is unavailable."); }
            return action;
        }
        let tab = self.tab;
        if self.component_ordering.is_empty() || tab != Tab::About {
            action = self.show_header(ui, session).or(action);
            ui.add_space(24.0);
        }
        if let Tab::People(list) = tab { return self.show_people(ui, list).or(action); }
        if tab == Tab::Creations { return self.show_creations(ui).or(action); }
        for component in self.component_ordering.clone() {
            match component {
                Component::UserProfileHeader => {
                    action = self.show_header(ui, session).or(action);
                }
                Component::Actions if self.sections.actions.is_some() => {
                    action = self.show_actions(ui).or(action);
                }
                Component::About if self.sections.about.is_some() => {
                    let about = self.sections.about.as_ref().unwrap();
                    let mut description = egui::text::LayoutJob::simple(
                        about.description.as_deref().filter(|text| !text.is_empty()).unwrap_or("No bio yet.").into(),
                        egui::TextStyle::Body.resolve(ui.style()), style::colors(ui.ctx()).content, ui.available_width(),
                    );
                    description.wrap.max_rows = 2;
                    ui.label(description);
                    if ui.link(RichText::new("More").color(style::colors(ui.ctx()).text)).clicked() {
                        self.about_visit += 1;
                        self.tab = Tab::AboutDetails;
                    }
                },
                Component::CurrentlyWearing if self.sections.currently_wearing.as_ref().is_some_and(|wearing| !wearing.assets.is_empty()) => {
                    action = self.show_wearing(ui, component).or(action);
                },
                Component::Experiences if self.sections.experiences.is_some() => {
                    action = self.show_featured(ui, component).or(action);
                },
                Component::Inventory if self.sections.inventory.as_ref().is_some_and(|inventory| !inventory.assets.is_empty()) => {
                    action = self.show_wearing(ui, component).or(action);
                },
                Component::FavoriteExperiences if self.sections.favorite_experiences.as_ref().is_some_and(|favorites| !favorites.experiences.is_empty()) => {
                    action = self.show_featured(ui, component).or(action);
                },
                _ => continue,
            }
            ui.add_space(24.0);
        }
        self.show_alias(ui.ctx());
        self.show_confirmation(ui.ctx());
        action
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn identity() -> Identity {
        Identity {
            id: 1, name: "Roblox".into(), display_name: "Roblox".into(),
            description: "Public Users biography".into(),
            is_banned: false, has_verified_badge: true,
        }
    }

    fn header(enabled: Option<bool>) -> Header {
        Header {
            user_id: 1,
            names: Names { primary_name: "Roblox".into(), username: "Roblox".into() }, is_verified: true,
            counts: Counts { friends_count: 0, followers_count: 24, followings_count: 1,
                is_friends_count_enabled: enabled, is_followers_count_enabled: enabled,
                is_followings_count_enabled: enabled },
        }
    }

    fn snapshot(header: Option<Header>) -> Platform {
        Platform { component_ordering: vec![Component::UserProfileHeader], components: Components { header, ..Default::default() } }
    }

    fn profile_frame(profile: &mut Profile, ctx: &egui::Context, width: f32, events: Vec<egui::Event>) -> (Option<Action>, egui::FullOutput) {
        let mut action = None;
        let session = profile.session.clone();
        let mut output = ctx.run_ui(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width, 1000.0))),
            events,
            ..Default::default()
        }, |ui| { action = profile.show(ui, session.as_ref()); });
        assert!(output.platform_output.commands.iter().all(|command| !matches!(command, egui::OutputCommand::OpenUrl(_))));
        output.textures_delta.clear();
        (action, output)
    }

    fn click_profile(profile: &mut Profile, ctx: &egui::Context, width: f32, label: &str) -> Option<Action> {
        let (_, output) = profile_frame(profile, ctx, width, Vec::new());
        let position = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == label || (label == "More actions" && matches!(text.galley.text(), "\u{f131}" | "\u{ea95}")) => Some(text.pos + text.galley.size() / 2.0),
            _ => None,
        }).unwrap_or_else(|| panic!("Missing profile control: {label}"));
        let events = |pressed| vec![egui::Event::PointerMoved(position), egui::Event::PointerButton {
            pos: position, button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
        }];
        profile_frame(profile, ctx, width, events(true));
        profile_frame(profile, ctx, width, events(false)).0
    }

    #[test]
    fn ordered_profile_collections_are_not_discarded_as_unknown_components() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut profile = Profile::new(true);
        profile.open(&ctx, 1);
        profile.merge_platform(crate::diagnostics::decode(serde_json::json!({
            "componentOrdering": ["Inventory", "FavoriteExperiences"],
            "components": {
                "Inventory": {"assets": [{"assetId":192,"itemType":"Bundle"},{"assetId":607702162,"itemType":"Asset"}]},
                "FavoriteExperiences": {"experiences": [{"universeId":994732206},{"universeId":1686885941}]}
            }
        }), PLATFORM_URL).unwrap(), true);
        profile.wearing.requested = true;
        profile.wearing.items = catalog_fixture();
        profile.featured_requested = true;
        profile.featured.games = catalog::test_experiences();
        let scroll = profile.scroll_id();
        let (_, output) = profile_frame(&mut profile, &ctx, 700.0, Vec::new());
        let labels: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::epaint::Shape::Text(text) => Some(text.galley.job.text.as_str()), _ => None,
        }).collect();
        assert!(labels.contains(&"Inventory"), "The original ordered Inventory component is missing.");
        assert!(labels.contains(&"Favorites"), "The original ordered FavoriteExperiences component is missing.");
        let position = |label| output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos), _ => None,
        }).unwrap();
        assert!(position("Inventory").y < position("Favorites").y);
        assert!(position("Korblox Deathspeaker").x < position("Roblox Baseball Cap").x);
        assert!(position("Blox Fruits").x < position("Brookhaven RP").x);
        assert!(!labels.contains(&"Korblox Deathspeaker Left Arm") && !labels.contains(&"Adopt Me!"));
        click_profile(&mut profile, &ctx, 700.0, "Roblox Baseball Cap");
        assert_eq!(profile.tab, Tab::Item(ItemType::Asset, 607702162));
        assert!(profile.close_drilldown());
        assert_eq!(profile.scroll_id(), scroll);
        assert!(matches!(click_profile(&mut profile, &ctx, 700.0, "Blox Fruits"), Some(Action::Experience(994732206))));
        profile.sections.inventory = None;
        profile.offline = false;
        assert_eq!(profile.tab, Tab::About);
        #[cfg(not(target_os = "android"))]
        {
            assert!(matches!(click_profile(&mut profile, &ctx, 700.0, "View All"), Some(Action::Login)));
            profile.session = Some(test_session());
            assert!(matches!(click_profile(&mut profile, &ctx, 700.0, "View All"), Some(Action::Favorites(1))));
        }
        profile.sections.favorite_experiences.as_mut().unwrap().experiences.clear();
        let (_, empty) = profile_frame(&mut profile, &ctx, 700.0, Vec::new());
        assert!(!empty.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if ["Favorites", "Inventory", "No experiences to display."].contains(&text.galley.text()))));
    }

    #[test]
    fn refreshed_collection_references_reject_inflight_metadata_from_the_same_viewer() {
        let ctx = egui::Context::default();
        let mut profile = Profile::new(true);
        profile.user = Some(156);
        profile.wearing.revision = 4;
        profile.featured_revision = 7;
        profile.wearing.items = catalog_fixture();
        profile.featured.games = catalog::test_experiences();
        profile.merge_platform(crate::diagnostics::decode(serde_json::json!({
            "componentOrdering": ["Inventory", "FavoriteExperiences"],
            "components": {"Inventory":{"assets":[]},"FavoriteExperiences":{"experiences":[]}}
        }), PLATFORM_URL).unwrap(), false);
        let scroll = profile.scroll_id();
        let items = profile.wearing.items.len();
        let games = profile.featured.games.len();
        profile.tx.send(Event::Wearing(0, 4, Ok(Vec::new()))).unwrap();
        profile.tx.send(Event::Featured(0, 7, Err("Old collection error".into()))).unwrap();
        profile.poll_cached(&ctx);
        assert_eq!(profile.wearing.items.len(), items);
        assert_eq!(profile.featured.games.len(), games);
        assert!(profile.featured_error.is_none());
        assert_eq!(profile.scroll_id(), scroll);
        assert!(!profile.wearing.requested && !profile.featured_requested);
        profile.tx.send(Event::Wearing(0, profile.wearing.revision, Ok(Vec::new()))).unwrap();
        profile.tx.send(Event::Featured(0, profile.featured_revision, Ok(Vec::new()))).unwrap();
        profile.poll_cached(&ctx);
        assert!(profile.wearing.items.is_empty() && profile.featured.games.is_empty());
        profile.sync_session(Some(test_session()));
        assert!(profile.sections.inventory.is_none() && profile.sections.favorite_experiences.is_none());
    }

    #[test]
    fn service_qr_action_opens_only_the_viewers_code_without_losing_the_profile() {
        let action: ProfileAction = serde_json::from_value(serde_json::json!("QrCode")).unwrap();
        assert_eq!(action.label(), Some("QR Code"));
        assert!(action.enabled(true, false));
        assert!(!action.enabled(false, true));
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut profile = Profile::new(true);
        profile.open(&ctx, 7);
        profile.offline = false;
        profile.component_ordering = vec![Component::Actions];
        profile.sections.actions = Some(serde_json::from_value(serde_json::json!({
            "buttons": [], "contextual": ["QrCode"]
        })).unwrap());
        let scroll = profile.scroll_id();
        click_profile(&mut profile, &ctx, 700.0, "More actions");
        assert!(matches!(click_profile(&mut profile, &ctx, 700.0, "QR Code"), Some(Action::Login)));
        profile.session = Some(test_session());
        click_profile(&mut profile, &ctx, 700.0, "More actions");
        assert!(matches!(click_profile(&mut profile, &ctx, 700.0, "QR Code"), Some(Action::QrCode)));
        assert_eq!(profile.scroll_id(), scroll);
        assert!(profile.writing.is_none() && profile.tab == Tab::About);
        profile.user = Some(156);
        click_profile(&mut profile, &ctx, 700.0, "More actions");
        assert!(click_profile(&mut profile, &ctx, 700.0, "QR Code").is_none());
        assert!(profile.writing.is_none());
    }

    #[test]
    fn inventory_and_favorites_contextual_actions_use_original_profile_destinations() {
        for (name, label) in [("ViewInventory", "Inventory"), ("ViewFavorites", "Favorites")] {
            let action: ProfileAction = serde_json::from_value(serde_json::json!(name)).unwrap();
            assert_eq!(action.label(), Some(label));
            assert_eq!(action.enabled(false, false), cfg!(not(target_os = "android")));
        }
        #[cfg(not(target_os = "android"))]
        {
            let ctx = egui::Context::default();
            crate::style::install(&ctx);
            let mut profile = Profile::new(true);
            profile.open(&ctx, 156);
            profile.offline = false;
            profile.component_ordering = vec![Component::Actions];
            profile.sections.actions = Some(serde_json::from_value(serde_json::json!({
                "buttons": [], "contextual": ["ViewInventory", "ViewFavorites"]
            })).unwrap());
            let scroll = profile.scroll_id();
            let generation = profile.account_generation;
            for label in ["Inventory", "Favorites"] {
                click_profile(&mut profile, &ctx, 700.0, "More actions");
                assert!(matches!(click_profile(&mut profile, &ctx, 700.0, label), Some(Action::Login)));
            }
            profile.session = Some(test_session());
            for label in ["Inventory", "Favorites"] {
                click_profile(&mut profile, &ctx, 700.0, "More actions");
                let action = click_profile(&mut profile, &ctx, 700.0, label);
                assert!(matches!((label, action), ("Inventory", Some(Action::Inventory(156))) | ("Favorites", Some(Action::Favorites(156)))));
            }
            assert_eq!(profile.user_id(), Some(156));
            assert_eq!(profile.scroll_id(), scroll);
            assert_eq!(profile.account_generation, generation);
            assert!(profile.writing.is_none());
        }
    }

    #[test]
    fn appearance_subactions_and_disabled_service_buttons_keep_their_actual_behavior() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut profile = Profile::new(true);
        profile.open(&ctx, 7);
        profile.offline = false;
        profile.session = Some(test_session());
        profile.component_ordering = vec![Component::Actions];
        profile.sections.actions = Some(serde_json::from_value(serde_json::json!({
            "buttons":[{"type":"EditAppearance","subActions":["EditAvatar","EditEmotes","SwitchAvatar","EditBackground","UnknownAction"]}],
            "contextual":[]
        })).unwrap());
        click_profile(&mut profile, &ctx, 700.0, "Edit Appearance");
        let (_, output) = profile_frame(&mut profile, &ctx, 700.0, Vec::new());
        let labels: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.text()), _ => None,
        }).collect();
        assert!(labels.contains(&"Edit Avatar") && labels.contains(&"Edit Emotes") && labels.contains(&"Switch Avatar") && labels.contains(&"Edit Background"));
        assert!(!labels.contains(&"UnknownAction"));
        assert!(matches!(click_profile(&mut profile, &ctx, 700.0, "Edit Emotes"), Some(Action::EditEmotes)));
        assert!(profile.writing.is_none() && profile.tab == Tab::About);
        egui::Popup::close_all(&ctx);
        click_profile(&mut profile, &ctx, 700.0, "Edit Appearance");
        assert!(matches!(click_profile(&mut profile, &ctx, 700.0, "Switch Avatar"), Some(Action::SwitchAvatar)));
        click_profile(&mut profile, &ctx, 700.0, "Edit Appearance");
        assert!(matches!(click_profile(&mut profile, &ctx, 700.0, "Edit Avatar"), Some(Action::Avatar(7))));
        click_profile(&mut profile, &ctx, 700.0, "Edit Appearance");
        assert!(click_profile(&mut profile, &ctx, 700.0, "Edit Background").is_none());
        assert!(profile.writing.is_none());
        egui::Popup::close_all(&ctx);
        profile.session = None;
        profile.sections.actions = Some(serde_json::from_value(serde_json::json!({
            "buttons":[{"type":"AddFriend","subActions":null,"disabledReason":"Unavailable"}],"contextual":[]
        })).unwrap());
        assert!(click_profile(&mut profile, &ctx, 700.0, "Connect").is_none());
        profile.sections.actions.as_mut().unwrap().buttons[0].disabled_reason = None;
        assert!(matches!(click_profile(&mut profile, &ctx, 700.0, "Connect"), Some(Action::Login)));
    }

    pub(crate) fn test_session() -> Arc<RobloxSession> {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/account", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&stream);
            loop {
                let mut line = String::new();
                assert!(reader.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" { break; }
            }
            let body = r#"{"id":7,"name":"test","displayName":"Test"}"#;
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        });
        let session = RobloxSession::validate_at("profile-test-session", &address).unwrap();
        server.join().unwrap();
        session
    }

    #[test]
    fn accepted_edits_defer_metadata_refresh_until_an_existing_favorite_write_finishes() {
        let ctx = egui::Context::default();
        let mut profile = Profile::new(true);
        profile.open(&ctx, 7);
        profile.sync_session(Some(test_session()));
        profile.header_requested = true;
        profile.tab = Tab::EditBio;
        profile.editor.saving = true;
        profile.item_favorites.insert((ItemType::Asset, 607702162), ItemFavorite { value: Some(false), loading: true, writing: true, error: None });
        let generation = profile.account_generation;
        profile.tx.send(Event::BioSaved(generation, profile.editor.generation, Ok("Accepted biography".into()))).unwrap();
        profile.offline = false;
        profile.poll(&ctx);
        assert_eq!(profile.account_generation, generation);
        assert!(!profile.header_requested && !profile.header_loading);
        assert!(profile.item_favorites[&(ItemType::Asset, 607702162)].writing);
        assert_eq!(profile.editor.bio.as_deref(), Some("Accepted biography"));
        profile.tx.send(Event::ItemFavorite(generation, (ItemType::Asset, 607702162), Ok(true))).unwrap();
        profile.poll(&ctx);
        profile.offline = true;
        assert!(profile.account_generation > generation && profile.header_requested && profile.header_loading);
        assert_eq!(profile.item_favorites[&(ItemType::Asset, 607702162)].value, Some(true));
        assert!(!profile.item_favorites[&(ItemType::Asset, 607702162)].writing);
        assert_eq!(profile.editor.bio.as_deref(), Some("Accepted biography"));
    }

    #[test]
    fn guest_social_refresh_updates_visible_metadata_without_requesting_a_private_list() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut profile = Profile::new(true);
        profile.open(&ctx, 1);
        profile.header_requested = true;
        profile.header = Some(header(Some(false)));
        profile.open_social(SocialList::Followers);
        let scroll = profile.scroll_id();
        profile.offline = false;
        click_profile(&mut profile, &ctx, 700.0, "Refresh");
        profile.offline = true;
        assert!(profile.header_loading && profile.body_loading);
        assert_eq!(profile.header.as_ref().unwrap().counts.followers_count, 24);
        assert_eq!(profile.scroll_id(), scroll);
        assert!(profile.tab == Tab::People(SocialList::Followers));
        assert!(!profile.people_requested && !profile.people_loading && profile.people.is_empty());
        let (_, output) = profile_frame(&mut profile, &ctx, 700.0, Vec::new());
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == "Log In")));
        assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == "No followers yet.")));
    }

    #[test]
    fn social_refresh_replaces_only_after_success_and_keeps_each_list_visit() {
        for width in [480.0, 700.0, 1440.0] {
            for (list, theme) in [
                (SocialList::Connections, egui::ThemePreference::Dark), (SocialList::Connections, egui::ThemePreference::Light),
                (SocialList::Followers, egui::ThemePreference::Dark), (SocialList::Followers, egui::ThemePreference::Light),
                (SocialList::Following, egui::ThemePreference::Dark), (SocialList::Following, egui::ThemePreference::Light),
            ] {
                let ctx = egui::Context::default();
                crate::style::install(&ctx);
                ctx.set_theme(theme);
                let mut profile = Profile::new(true);
                profile.open(&ctx, 1);
                profile.sync_session(Some(test_session()));
                profile.header_requested = true;
                profile.header = Some(header(Some(true)));
                profile.open_social(list);
                let person = |id| Person { id, name: format!("user{id}"), display_name: format!("Person {id}") };
                profile.people = vec![person(42), person(8)];
                profile.people_requested = true;
                profile.people_cursor = Some("previous-page".into());
                profile.people_textures.insert(42, ctx.load_texture("retained-person", egui::ColorImage::filled([1, 1], egui::Color32::BLUE), Default::default()));
                let texture = profile.people_textures[&42].id();
                let scroll = profile.scroll_id();
                let old = profile.people_generation;
                profile.offline = false;
                click_profile(&mut profile, &ctx, width, "Refresh");
                profile.offline = true;
                let generation = profile.people_generation;
                assert!(generation > old && profile.people_loading);
                assert_eq!(profile.scroll_id(), scroll);
                assert_eq!(profile.people.iter().map(|person| person.id).collect::<Vec<_>>(), [42, 8]);
                assert_eq!(profile.people_textures[&42].id(), texture);
                profile.tx.send(Event::People(old, true, Ok(PeoplePage { data: vec![person(99)], next_page_cursor: None }))).unwrap();
                profile.tx.send(Event::PeopleImages(old, vec![(42, egui::ColorImage::filled([1, 1], egui::Color32::RED))])).unwrap();
                profile.tx.send(Event::People(generation, false, Err("Refresh failed".into()))).unwrap();
                profile.poll_cached(&ctx);
                assert_eq!(profile.people_error.as_deref(), Some("Refresh failed"));
                assert_eq!(profile.people.iter().map(|person| person.id).collect::<Vec<_>>(), [42, 8]);
                assert_eq!(profile.people_textures[&42].id(), texture);
                assert_eq!(profile.people_images_loading, 0);
                profile.tx.send(Event::People(generation, false, Ok(PeoplePage { data: vec![person(19), person(42)], next_page_cursor: Some("next".into()) }))).unwrap();
                profile.tx.send(Event::People(generation, true, Ok(PeoplePage { data: vec![person(42), person(77)], next_page_cursor: None }))).unwrap();
                profile.poll_cached(&ctx);
                assert_eq!(profile.people.iter().map(|person| person.id).collect::<Vec<_>>(), [19, 42, 77]);
                assert!(profile.people_error.is_none());
                assert_eq!(profile.scroll_id(), scroll);
                profile.people_loading = true;
                profile.offline = false;
                click_profile(&mut profile, &ctx, width, "Refresh");
                assert_eq!(profile.people_generation, generation);
                profile.offline = true;
                assert!(profile.close_drilldown());
                profile.open_social(list);
                assert_ne!(profile.scroll_id(), scroll);
            }
        }
    }

    #[test]
    fn refreshed_identity_rejects_old_reads_and_does_not_revert_accepted_names() {
        let ctx = egui::Context::default();
        let session = test_session();
        let mut profile = Profile::new(true);
        profile.open(&ctx, 7);
        profile.sync_session(Some(session.clone()));
        profile.identity_revision = 2;
        profile.loading = true;
        profile.portrait_loading = true;
        let previous = session.names();
        session.set_display_name("Accepted name");
        profile.tx.send(Event::Identity(1, Some(previous.clone()), Err("Old failure".into()))).unwrap();
        profile.tx.send(Event::Portrait(1, None)).unwrap();
        profile.poll_cached(&ctx);
        assert!(profile.loading && profile.portrait_loading && profile.errors.is_empty());
        profile.tx.send(Event::Identity(2, Some(previous), Ok(Box::new(Identity { id: 7, name: "test".into(), display_name: "Test".into(), ..identity() })))).unwrap();
        profile.tx.send(Event::Portrait(2, Some(egui::ColorImage::filled([1, 1], egui::Color32::BLUE)))).unwrap();
        profile.poll_cached(&ctx);
        assert_eq!(session.display_name(), "Accepted name");
        assert_eq!(profile.identity.as_ref().unwrap().display_name, "Accepted name");
        let portrait = profile.portrait.as_ref().unwrap().id();
        profile.tx.send(Event::Portrait(2, None)).unwrap();
        profile.poll_cached(&ctx);
        assert_eq!(profile.portrait.as_ref().unwrap().id(), portrait);
        profile.tx.send(Event::Identity(2, Some(session.names()), Ok(Box::new(Identity { id: 7, name: "fresh_username".into(), display_name: "Fresh name".into(), ..identity() })))).unwrap();
        profile.poll_cached(&ctx);
        assert_eq!(session.display_name(), "Fresh name");
        assert_eq!(session.username(), "fresh_username");
        assert!(Arc::ptr_eq(profile.session.as_ref().unwrap(), &session));
    }

    #[test]
    fn profile_refresh_retains_the_route_account_and_successful_content() {
        for width in [480.0, 700.0, 1440.0] {
            for (tab, theme) in [
                (Tab::About, egui::ThemePreference::Dark), (Tab::About, egui::ThemePreference::Light),
                (Tab::AboutDetails, egui::ThemePreference::Dark), (Tab::AboutDetails, egui::ThemePreference::Light),
            ] {
                let ctx = egui::Context::default();
                crate::style::install(&ctx);
                ctx.set_theme(theme);
                let session = test_session();
                let mut profile = Profile::new(true);
                profile.open(&ctx, 1);
                profile.sync_session(Some(session.clone()));
                profile.identity = Some(identity());
                profile.header = Some(header(Some(true)));
                profile.header_requested = true;
                profile.component_ordering = vec![Component::UserProfileHeader, Component::About, Component::CurrentlyWearing, Component::Experiences];
                profile.sections.about = Some(serde_json::from_value(serde_json::json!({"description":"Retained biography"})).unwrap());
                profile.sections.currently_wearing = Some(CurrentlyWearing { assets: Vec::new() });
                profile.sections.experiences = Some(FeaturedExperiences { experiences: Vec::new() });
                profile.sections.actions = Some(ProfileActions { buttons: vec![ActionButton { action: ProfileAction::AddFriend, sub_actions: None, disabled_reason: None }], contextual: ContextualActions::Flat(Vec::new()) });
                profile.component_ordering.insert(1, Component::Actions);
                profile.wearing.items = catalog_fixture();
                profile.wearing.requested = true;
                profile.featured.games = catalog::test_experiences();
                profile.featured_requested = true;
                profile.item_favorites.insert((ItemType::Asset, 607702162), ItemFavorite { value: Some(true), ..Default::default() });
                profile.tab = tab;
                let scroll = profile.scroll_id();
                let generation = profile.account_generation;
                let games = profile.featured.games.len();
                profile.offline = false;
                click_profile(&mut profile, &ctx, width, "Refresh");
                profile.offline = true;
                assert_eq!(profile.tab, tab);
                assert_eq!(profile.scroll_id(), scroll);
                assert!(Arc::ptr_eq(profile.session.as_ref().unwrap(), &session));
                assert_eq!(profile.header.as_ref().unwrap().counts.followers_count, 24);
                assert_eq!(profile.sections.about.as_ref().unwrap().description.as_deref(), Some("Retained biography"));
                assert_eq!(profile.wearing.items.len(), catalog_fixture().len());
                assert_eq!(profile.featured.games.len(), games);
                assert_eq!(profile.item_favorites[&(ItemType::Asset, 607702162)].value, Some(true));
                assert!(profile.header_loading && profile.body_loading);
                let refresh = profile.account_generation;
                profile.offline = false;
                click_profile(&mut profile, &ctx, width, "Refresh");
                profile.offline = true;
                assert_eq!(profile.account_generation, refresh);
                if tab == Tab::About {
                    profile.offline = false;
                    assert!(click_profile(&mut profile, &ctx, width, "Connect").is_none());
                    profile.offline = true;
                    assert!(profile.writing.is_none());
                }
                assert!(refresh > generation);
                profile.tx.send(Event::Header(generation, Err("Old header failure".into()))).unwrap();
                profile.tx.send(Event::Supplement(generation, Err("Old details failure".into()))).unwrap();
                profile.tx.send(Event::Identity(profile.identity_revision, None, Ok(Box::new(identity())))).unwrap();
                profile.tx.send(Event::Portrait(profile.identity_revision, None)).unwrap();
                profile.tx.send(Event::Header(refresh, Err("Refresh header failed".into()))).unwrap();
                profile.tx.send(Event::Supplement(refresh, Err("Refresh details failed".into()))).unwrap();
                profile.poll_cached(&ctx);
                assert_eq!(profile.header_error.as_deref(), Some("Refresh header failed"));
                assert_eq!(profile.body_error.as_deref(), Some("Refresh details failed"));
                assert_eq!(profile.sections.about.as_ref().unwrap().description.as_deref(), Some("Retained biography"));
                assert_eq!(profile.wearing.items.len(), catalog_fixture().len());
                assert_eq!(profile.featured.games.len(), games);
                profile.offline = false;
                click_profile(&mut profile, &ctx, width, "Refresh");
                profile.offline = true;
                let refresh = profile.account_generation;
                profile.tx.send(Event::Header(refresh, Ok(Box::new(snapshot(Some(header(Some(false)))))))).unwrap();
                profile.poll_cached(&ctx);
                assert!(profile.sections.about.is_some() && profile.body_loading);
                profile.tx.send(Event::Supplement(refresh, Err("Supplement failed".into()))).unwrap();
                profile.poll_cached(&ctx);
                assert!(profile.sections.about.is_some());
                profile.offline = false;
                click_profile(&mut profile, &ctx, width, "Retry details");
                profile.offline = true;
                assert!(profile.body_loading && profile.body_error.is_none());
                profile.tx.send(Event::Supplement(refresh, Ok(Box::new(snapshot(None))))).unwrap();
                profile.poll_cached(&ctx);
                assert!(profile.sections.about.is_none() && profile.sections.currently_wearing.is_none() && profile.sections.experiences.is_none());
                assert!(profile.wearing.items.is_empty() && profile.featured.games.is_empty());
                assert_eq!(profile.scroll_id(), scroll);
                assert_eq!(profile.tab, tab);
                assert!(profile.header_error.is_none() && profile.body_error.is_none());
            }
        }
    }

    #[test]
    fn cached_excursion_results_update_names_and_reject_the_previous_account() {
        let ctx = egui::Context::default();
        let session = test_session();
        let mut app = crate::ClientApp::new(&ctx, crate::LaunchOptions { offline: true, ..Default::default() });
        app.account.session = Some(session.clone());
        app.open_profile(&ctx, 7);
        app.poll(&ctx);
        let mut own_header = header(Some(true));
        own_header.user_id = 7;
        own_header.names = Names { primary_name: "Test".into(), username: "test".into() };
        app.profile.header = Some(own_header);
        app.profile.header_requested = true;
        let generation = app.profile.account_generation;
        let editor_generation = app.profile.editor.generation;
        let tx = app.profile.tx.clone();
        app.profile.featured.games = crate::catalog::test_experiences();
        let selected = app.profile.featured.games[0].clone();
        app.open_experience(&ctx, selected.universe_id);
        assert_eq!(app.details.game.as_ref().unwrap().name, selected.name);
        app.open_profile(&ctx, 1);
        app.poll(&ctx);
        app.profile.header = Some(header(Some(true)));
        app.profile.header_requested = true;
        tx.send(Event::NameSaved(generation, editor_generation, Ok("New Display".into()))).unwrap();
        app.poll(&ctx);
        assert_eq!(session.display_name(), "New Display");
        assert_eq!(app.profile.header.as_ref().unwrap().names.primary_name, "Roblox");
        assert_eq!(app.profile_excursions[0].profile.header.as_ref().unwrap().names.primary_name, "New Display");
        assert!(Arc::ptr_eq(app.profile_excursions[0].profile.session.as_ref().unwrap(), &session));
        app.account.session = None;
        tx.send(Event::Header(generation, Ok(Box::new(snapshot(Some(header(Some(true)))))))).unwrap();
        tx.send(Event::NameSaved(generation, editor_generation, Ok("Stale".into()))).unwrap();
        app.poll(&ctx);
        let cached = &app.profile_excursions[0].profile;
        assert!(cached.header.is_none() && cached.session.is_none());
        assert!(!cached.header_requested);
        assert!(cached.action_notice.is_none());
        assert_eq!(session.display_name(), "New Display");
    }

    #[test]
    fn creations_refresh_retains_navigation_and_successes_and_rejects_old_pages() {
        let session = test_session();
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            for width in [480.0, 700.0, 1440.0] {
                let ctx = egui::Context::default();
                crate::style::install(&ctx);
                ctx.set_theme(theme);
                let mut profile = Profile::new(true);
                profile.open(&ctx, 1);
                profile.sync_session(Some(session.clone()));
                profile.header_requested = true;
                profile.header = Some(header(Some(true)));
                let main_scroll = profile.scroll_id();
                profile.tab = Tab::Creations;
                let scroll = profile.scroll_id();
                let (_, output) = profile_frame(&mut profile, &ctx, width, Vec::new());
                assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == "No public experiences.")));
                let page = |id, cursor| CreationPage {
                    data: vec![Creation { id, name: format!("Experience {id}"), description: String::new(), root_place: Some(Place { id: id + 100 }) }],
                    next_page_cursor: cursor,
                };
                profile.creations_requested = true;
                profile.tx.send(Event::Creations(0, false, "Roblox".into(), Ok(page(42, Some("next".into()))))).unwrap();
                profile.poll(&ctx);
                let account_generation = profile.account_generation;
                profile.load_creations(&ctx, true);
                let generation = profile.creations_generation;
                assert_eq!(generation, 1);
                assert_eq!(profile.tab, Tab::Creations);
                assert_eq!(profile.scroll_id(), scroll);
                assert_eq!(profile.account_generation, account_generation);
                assert!(Arc::ptr_eq(profile.session.as_ref().unwrap(), &session));
                assert!(profile.cursor.is_none());
                assert_eq!(profile.creations.games[0].universe_id, 42);
                profile.tx.send(Event::Creations(0, true, "Old".into(), Ok(page(99, Some("old".into()))))).unwrap();
                profile.tx.send(Event::Creations(0, false, "Old".into(), Err("Old error".into()))).unwrap();
                profile.poll(&ctx);
                assert!(profile.cursor.is_none() && profile.creations_error.is_none());
                assert_eq!(profile.creations.games.len(), 1);
                profile.tx.send(Event::Creations(generation, false, "Roblox".into(), Err("Refresh failed".into()))).unwrap();
                profile.poll(&ctx);
                assert_eq!(profile.creations.games[0].universe_id, 42);
                assert_eq!(profile.creations_error.as_deref(), Some("Refresh failed"));
                profile.load_creations(&ctx, false);
                assert_eq!(profile.creations_generation, generation);
                profile.tx.send(Event::Creations(generation, false, "Roblox".into(), Ok(page(43, Some("next".into()))))).unwrap();
                profile.poll(&ctx);
                assert_eq!(profile.creations.games.len(), 1);
                assert_eq!(profile.creations.games[0].universe_id, 43);
                profile.tx.send(Event::Creations(generation, true, "Roblox".into(), Ok(page(43, Some("last".into()))))).unwrap();
                profile.tx.send(Event::Creations(generation, true, "Roblox".into(), Ok(page(44, None)))).unwrap();
                profile.poll(&ctx);
                assert_eq!(profile.creations.games.iter().map(|game| game.universe_id).collect::<Vec<_>>(), [43, 44]);
                profile.creations_loading = true;
                profile.offline = false;
                click_profile(&mut profile, &ctx, width, "Refresh");
                assert_eq!(profile.creations_generation, generation);
                assert!(profile.creations_loading && profile.cursor.is_none());
                profile.offline = true;
                profile.creations_loading = false;
                assert!(profile.close_drilldown());
                assert_eq!(profile.scroll_id(), main_scroll);
            }
        }
    }

    #[test]
    #[ignore = "uses live public Roblox creations APIs"]
    fn live_creations_refresh_keeps_the_profile_and_handles_missing_name_metadata() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut profile = Profile::new(false);
        profile.user = Some(1);
        profile.header_requested = true;
        profile.tab = Tab::Creations;
        profile.load_creations(&ctx, false);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while profile.creations_loading && std::time::Instant::now() < deadline {
            profile.poll(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!profile.creations_loading, "Creations request timed out");
        assert!(profile.creations_error.is_none(), "{:?}", profile.creations_error);
        assert!(profile.identity.is_none() && profile.header.is_none());
        let scroll = profile.scroll_id();
        let count = profile.creations.games.len();
        click_profile(&mut profile, &ctx, 700.0, "Refresh");
        assert_eq!(profile.tab, Tab::Creations);
        assert_eq!(profile.creations_generation, 1);
        assert_eq!(profile.scroll_id(), scroll);
        assert_eq!(profile.creations.games.len(), count);
        assert!(profile.creations_loading);
        while profile.creations_loading && std::time::Instant::now() < deadline {
            profile.poll(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!profile.creations_loading, "Refresh timed out");
        assert!(profile.creations_error.is_none(), "{:?}", profile.creations_error);
    }

    #[test]
    fn alias_names_and_moderation_follow_the_actual_service_contract() {
        let profiles: AliasProfiles = serde_json::from_slice(include_bytes!("../tests/fixtures/profile-names.json")).unwrap();
        let names = profiles.for_user(1).unwrap();
        assert!(names.alias.is_none());
        assert_eq!(names.display_name.as_deref(), Some("Roblox"));
        let profiles: AliasProfiles = serde_json::from_slice(include_bytes!("../tests/fixtures/profile-names.json")).unwrap();
        assert!(profiles.for_user(7).is_err());
        for (status, accepted) in [("Success", true), ("Moderated", false), ("Unknown", false)] {
            let reply: AliasReply = serde_json::from_value(serde_json::json!({"status":status})).unwrap();
            assert_eq!(reply.accepted().is_ok(), accepted);
        }
        assert!(serde_json::from_str::<AliasReply>("{}").is_err());
    }

    #[test]
    fn alias_dialog_retains_unicode_input_rejection_and_main_scroll() {
        let session = test_session();
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            for width in [480.0, 700.0, 1440.0] {
                let ctx = egui::Context::default();
                crate::style::install(&ctx);
                ctx.set_theme(theme);
                let mut profile = Profile::new(true);
                profile.open(&ctx, 1);
                profile.sync_session(Some(session.clone()));
                profile.header_requested = true;
                profile.header = Some(header(Some(true)));
                let scroll = profile.scroll_id();
                assert!(profile.select_action(&ctx, ProfileAction::EditAlias).is_none());
                let generation = profile.account_generation;
                let editor_generation = profile.editor.generation;
                profile.tx.send(Event::AliasNames(generation, editor_generation, Err("Names unavailable".into()))).unwrap();
                profile.poll(&ctx);
                assert!(profile.alias_names.is_none());
                assert_eq!(profile.editor.name_error.as_deref(), Some("Names unavailable"));
                profile.load_alias(&ctx);
                let editor_generation = profile.editor.generation;
                profile.tx.send(Event::AliasNames(generation, editor_generation, Ok(AliasNames { alias: Some("小龍🐉".into()), display_name: Some("Roblox".into()) }))).unwrap();
                profile.poll(&ctx);
                assert!(profile.alias_open && profile.alias_names.is_some());
                profile_frame(&mut profile, &ctx, width, Vec::new());
                click_profile(&mut profile, &ctx, width, "小龍🐉");
                profile_frame(&mut profile, &ctx, width, vec![egui::Event::Text("界".repeat(30))]);
                assert_eq!(profile.editor.name_draft.chars().count(), 20);
                let draft = profile.editor.name_draft.clone();
                profile.editor.saving = true;
                profile.offline = false;
                click_profile(&mut profile, &ctx, width, "Save");
                click_profile(&mut profile, &ctx, width, "Clear");
                click_profile(&mut profile, &ctx, width, "Cancel");
                assert!(profile.close_dialog());
                assert!(profile.alias_open);
                assert_eq!(profile.editor.name_draft, draft);
                profile.load_header(&ctx);
                assert_eq!(profile.account_generation, generation);
                profile.tx.send(Event::AliasSaved(generation, editor_generation, Err("Connection failed".into()))).unwrap();
                profile.poll(&ctx);
                assert!(profile.alias_open && profile.editor.name_valid && !profile.editor.saving);
                assert_eq!(profile.editor.name_draft, draft);
                profile.tx.send(Event::AliasSaved(generation, editor_generation, Ok(AliasReply { status: AliasStatus::Moderated }))).unwrap();
                profile.poll(&ctx);
                assert!(!profile.editor.name_valid);
                assert_eq!(profile.editor.name_draft, draft);
                assert!(profile.action_notice.is_none());
                click_profile(&mut profile, &ctx, width, "Save");
                assert!(!profile.editor.saving);
                click_profile(&mut profile, &ctx, width, "Clear");
                assert!(profile.editor.name_draft.is_empty() && profile.editor.name_valid);
                click_profile(&mut profile, &ctx, width, "Cancel");
                assert!(!profile.alias_open);
                assert_eq!(profile.scroll_id(), scroll);
                profile.tx.send(Event::AliasNames(generation, editor_generation, Ok(AliasNames { alias: Some("Late".into()), display_name: None }))).unwrap();
                profile.poll(&ctx);
                assert!(profile.alias_names.is_none());
            }
        }
    }

    #[test]
    fn accepted_alias_refreshes_matching_history_without_replacing_the_account() {
        let ctx = egui::Context::default();
        let session = test_session();
        let mut app = crate::ClientApp::new(&ctx, crate::LaunchOptions { offline: true, ..Default::default() });
        app.account.session = Some(session.clone());
        app.open_profile(&ctx, 1);
        app.poll(&ctx);
        app.profile.header_requested = true;
        app.profile.header = Some(header(Some(true)));
        let parent_scroll = app.profile.scroll_id();
        app.open_profile(&ctx, 2);
        app.poll(&ctx);
        app.profile.header_requested = true;
        app.open_profile(&ctx, 1);
        app.poll(&ctx);
        app.profile.header_requested = true;
        app.profile.load_alias(&ctx);
        let generation = app.profile.account_generation;
        let editor_generation = app.profile.editor.generation;
        app.profile.tx.send(Event::AliasSaved(generation, editor_generation, Ok(AliasReply { status: AliasStatus::Success }))).unwrap();
        app.profile.offline = false;
        app.poll(&ctx);
        assert!(app.profile.header_requested);
        app.profile.offline = true;
        assert!(!app.profile.alias_open);
        assert_eq!(app.profile.action_notice.as_deref(), Some("Nickname updated."));
        let parent = &mut app.profile_history[0];
        parent.item_favorites.insert((ItemType::Asset, 607702162), ItemFavorite { writing: true, ..Default::default() });
        parent.offline = false;
        let parent_generation = parent.account_generation;
        parent.load_header(&ctx);
        assert_eq!(parent.account_generation, parent_generation);
        assert!(parent.item_favorites[&(ItemType::Asset, 607702162)].writing);
        parent.offline = true;
        assert!(!app.profile_history[0].header_requested);
        assert!(app.profile_history[1].header_requested);
        assert_eq!(app.profile_history[0].scroll_id(), parent_scroll);
        assert_eq!(session.username(), "test");
        assert_eq!(session.display_name(), "Test");
        app.profile.load_alias(&ctx);
        let editor_generation = app.profile.editor.generation;
        app.account.session = None;
        app.poll(&ctx);
        app.profile.tx.send(Event::AliasSaved(generation, editor_generation, Ok(AliasReply { status: AliasStatus::Success }))).unwrap();
        app.poll(&ctx);
        assert!(!app.profile.alias_open && app.profile.action_notice.is_none());
        assert!(!app.profile.take_alias_change());
        let mut guest = Profile::new(true);
        guest.open(&ctx, 1);
        assert!(matches!(guest.select_action(&ctx, ProfileAction::EditAlias), Some(Action::Login)));
        crate::style::install(&ctx);
        guest.sync_session(Some(session));
        guest.user = Some(7);
        guest.header_requested = true;
        guest.offline = false;
        guest.component_ordering = vec![Component::Actions];
        guest.sections.actions = Some(ProfileActions { buttons: vec![ActionButton { action: ProfileAction::EditAlias, sub_actions: None, disabled_reason: None }], contextual: ContextualActions::Flat(Vec::new()) });
        click_profile(&mut guest, &ctx, 700.0, "Customize name");
        assert!(!guest.alias_open);
    }

    #[test]
    fn accepted_account_names_update_cached_profile_history_without_resetting_navigation() {
        let ctx = egui::Context::default();
        let session = test_session();
        let mut app = crate::ClientApp::new(&ctx, crate::LaunchOptions { offline: true, ..Default::default() });
        app.account.session = Some(session.clone());
        app.open_profile(&ctx, 7);
        app.poll(&ctx);
        app.profile.identity = Some(Identity { id: 7, name: "test".into(), display_name: "Test".into(), ..identity() });
        app.profile.header = Some(Header { user_id: 7, names: Names { primary_name: "Test".into(), username: "test".into() }, ..header(Some(true)) });
        app.profile.wearing.items = catalog_fixture();
        app.profile.open_item(&ctx, ItemType::Bundle, 192);
        app.profile.open_item(&ctx, ItemType::Asset, 607702162);
        let scroll = app.profile.scroll_id();
        let generation = app.profile.account_generation;
        app.open_profile(&ctx, 1);
        app.poll(&ctx);
        app.profile.header = Some(header(Some(true)));
        session.set_names(rustudio_account::Profile { id: 7, name: "NewUsername".into(), display_name: "New Display".into() });
        app.poll(&ctx);
        assert_eq!(app.profile.header.as_ref().unwrap().names.primary_name, "Roblox");
        let parent = &mut app.profile_history[0];
        assert_eq!(parent.header.as_ref().unwrap().names.primary_name, "New Display");
        assert_eq!(parent.header.as_ref().unwrap().names.username, "NewUsername");
        assert_eq!(parent.identity.as_ref().unwrap().name, "NewUsername");
        assert_eq!(parent.header.as_ref().unwrap().counts.followers_count, 24);
        assert_eq!(parent.account_generation, generation);
        assert_eq!(parent.scroll_id(), scroll);
        assert_eq!(parent.item.as_ref().unwrap().id, 607702162);
        assert_eq!(parent.item_history[0].0.id, 192);
        parent.merge_platform(snapshot(Some(Header { user_id: 7, names: Names { primary_name: "Test".into(), username: "test".into() }, ..header(Some(true)) })), true);
        assert_eq!(parent.header.as_ref().unwrap().names.primary_name, "New Display");
        assert_eq!(parent.header.as_ref().unwrap().names.username, "NewUsername");
        session.set_display_name("Final Display");
        app.poll(&ctx);
        let parent = &mut app.profile_history[0];
        assert_eq!(parent.header.as_ref().unwrap().names.primary_name, "Final Display");
        parent.merge_platform(snapshot(Some(Header { user_id: 7, names: Names { primary_name: "Test".into(), username: "test".into() }, ..header(Some(true)) })), true);
        assert_eq!(parent.header.as_ref().unwrap().names.primary_name, "Final Display");
        parent.merge_platform(snapshot(Some(Header { user_id: 7, names: Names { primary_name: "test".into(), username: "test".into() }, ..header(Some(true)) })), true);
        assert_eq!(parent.header.as_ref().unwrap().names.primary_name, "NewUsername");
        parent.merge_platform(snapshot(Some(Header { user_id: 7, names: Names { primary_name: "Server-selected primary".into(), username: "test".into() }, ..header(Some(true)) })), true);
        assert_eq!(parent.header.as_ref().unwrap().names.primary_name, "Server-selected primary");
        assert_eq!(parent.header.as_ref().unwrap().names.username, "NewUsername");
        parent.clear_platform();
        parent.merge_platform(snapshot(Some(Header { user_id: 7, names: Names { primary_name: "Fresh service primary".into(), username: "NewUsername".into() }, ..header(Some(true)) })), true);
        assert_eq!(parent.header.as_ref().unwrap().names.primary_name, "Fresh service primary");
        app.back_profile();
        assert_eq!(app.profile.scroll_id(), scroll);
        assert!(Arc::ptr_eq(app.profile.session.as_ref().unwrap(), &session));
    }

    #[test]
    #[cfg(not(target_os = "android"))]
    fn username_access_requires_a_current_editor_and_keeps_errors_and_shortfall_truthful() {
        for width in [480.0, 700.0, 1440.0] {
            for theme in [egui::ThemePreference::Dark, egui::ThemePreference::Light] {
                let ctx = egui::Context::default();
                crate::style::install(&ctx);
                ctx.set_theme(theme);
                let mut profile = Profile::new(true);
                profile.open(&ctx, 7);
                profile.sync_session(Some(test_session()));
                profile.select_action(&ctx, ProfileAction::EditProfile);
                let generation = profile.account_generation;
                let editor_generation = profile.editor.generation;
                profile.editor.username_loading = true;
                profile.tx.send(Event::UsernameAccess(generation, editor_generation, Err("Price unavailable".into()))).unwrap();
                profile.poll(&ctx);
                assert!(!profile.editor.username_loading && !profile.editor.username_ready);
                assert_eq!(profile.editor.username_error.as_deref(), Some("Price unavailable"));
                assert!(profile_frame(&mut profile, &ctx, width, Vec::new()).0.is_none());
                profile.editor.username_error = None;
                profile.tx.send(Event::UsernameAccess(generation, editor_generation, Ok(750))).unwrap();
                profile.poll(&ctx);
                assert_eq!(profile.editor.username_shortfall, Some(750));
                assert!(profile_frame(&mut profile, &ctx, width, Vec::new()).0.is_none());
                assert!(profile.close_dialog());
                assert!(profile.editor.username_shortfall.is_none());
                profile.tx.send(Event::UsernameAccess(generation, editor_generation, Ok(0))).unwrap();
                profile.poll(&ctx);
                assert!(matches!(profile_frame(&mut profile, &ctx, width, Vec::new()).0, Some(Action::Username)));
                assert!(profile_frame(&mut profile, &ctx, width, Vec::new()).0.is_none());
                assert!(profile.action_notice.is_none());
                assert!(profile.close_drilldown());
                profile.tx.send(Event::UsernameAccess(generation, editor_generation, Ok(0))).unwrap();
                profile.poll(&ctx);
                assert!(!profile.editor.username_ready);
                assert_eq!(profile.tab, Tab::About);
            }
        }
    }

    #[test]
    #[cfg(not(target_os = "android"))]
    fn username_metadata_changes_only_after_a_current_account_result_and_preserves_the_session() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let session = test_session();
        let mut profile = Profile::new(true);
        profile.open(&ctx, 7);
        profile.sync_session(Some(session.clone()));
        profile.select_action(&ctx, ProfileAction::EditProfile);
        profile.editor.bio = Some("Kept biography".into());
        let generation = profile.account_generation;
        let editor_generation = profile.editor.generation;
        profile.tx.send(Event::UsernameResumed(generation, editor_generation, Err("Session validation failed".into()))).unwrap();
        profile.poll(&ctx);
        assert_eq!(session.username(), "test");
        assert!(profile.action_notice.is_none());
        assert_eq!(profile.editor.username_error.as_deref(), Some("Session validation failed"));
        profile.editor.username_error = None;
        profile.tx.send(Event::UsernameResumed(generation, editor_generation, Ok(session.profile.clone()))).unwrap();
        profile.poll(&ctx);
        assert!(profile.action_notice.is_none());
        profile.tx.send(Event::UsernameResumed(generation, editor_generation, Ok(rustudio_account::Profile {
            id: 7, name: "ChangedUsername".into(), display_name: "Changed Display".into(),
        }))).unwrap();
        profile.poll(&ctx);
        assert!(Arc::ptr_eq(&session, profile.session.as_ref().unwrap()));
        assert_eq!(session.username(), "ChangedUsername");
        assert_eq!(session.display(), "Changed Display (@ChangedUsername)");
        assert_eq!(profile.editor.bio.as_deref(), Some("Kept biography"));
        assert_eq!(profile.tab, Tab::EditProfile);
        assert_eq!(profile.action_notice.as_deref(), Some("Username updated."));
        profile.sync_session(Some(test_session()));
        profile.tx.send(Event::UsernameAccess(generation, editor_generation, Ok(0))).unwrap();
        profile.tx.send(Event::UsernameResumed(generation, editor_generation, Ok(rustudio_account::Profile {
            id: 7, name: "LateUsername".into(), display_name: "Late display".into(),
        }))).unwrap();
        profile.poll(&ctx);
        assert_eq!(profile.session.as_ref().unwrap().username(), "test");
        assert!(!profile.editor.username_ready && profile.action_notice.is_none());
    }

    #[test]
    fn profile_edit_entry_requires_own_account_and_bio_has_internal_back_navigation() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut profile = Profile::new(true);
        profile.open(&ctx, 1);
        profile.component_ordering = vec![Component::Actions];
        profile.sections.actions = Some(ProfileActions { buttons: vec![ActionButton { action: ProfileAction::EditProfile, sub_actions: None, disabled_reason: None }], contextual: ContextualActions::Flat(Vec::new()) });
        profile.offline = false;
        assert!(matches!(click_profile(&mut profile, &ctx, 700.0, "Edit Profile"), Some(Action::Login)));
        profile.sync_session(Some(test_session()));
        profile.component_ordering = vec![Component::Actions];
        profile.sections.actions = Some(ProfileActions { buttons: vec![ActionButton { action: ProfileAction::EditProfile, sub_actions: None, disabled_reason: None }], contextual: ContextualActions::Flat(Vec::new()) });
        assert!(click_profile(&mut profile, &ctx, 700.0, "Edit Profile").is_none());
        assert_eq!(profile.tab, Tab::About);
        profile.offline = true;
        profile.user = Some(7);
        profile.select_action(&ctx, ProfileAction::EditProfile);
        assert_eq!(profile.tab, Tab::EditProfile);
        let previous_editor = profile.editor.generation;
        profile.load_bio(&ctx);
        profile.tx.send(Event::Bio(profile.account_generation, previous_editor, Ok(Identity { id: 7, description: "Stale reopened biography".into(), ..identity() }))).unwrap();
        profile.tx.send(Event::BioSaved(profile.account_generation, previous_editor, Ok("Stale reopened save".into()))).unwrap();
        profile.tx.send(Event::NameValidated(profile.account_generation, previous_editor, 0, Ok(()))).unwrap();
        profile.tx.send(Event::NameSaved(profile.account_generation, previous_editor, Ok("Stale reopened name".into()))).unwrap();
        profile.poll(&ctx);
        assert!(profile.editor.bio.is_none() && profile.action_notice.is_none());
        profile.tx.send(Event::Bio(profile.account_generation, profile.editor.generation, Ok(Identity { id: 7, description: String::new(), ..identity() }))).unwrap();
        profile.poll(&ctx);
        click_profile(&mut profile, &ctx, 700.0, "About");
        assert_eq!(profile.tab, Tab::EditBio);
        click_profile(&mut profile, &ctx, 700.0, "Write about yourself");
        profile_frame(&mut profile, &ctx, 700.0, vec![egui::Event::Text("New biography\n第二行".into())]);
        assert_eq!(profile.editor.draft, "New biography\n第二行");
        assert!(profile.action_notice.is_none());
        assert!(profile.close_drilldown());
        assert_eq!(profile.tab, Tab::EditProfile);
        assert!(profile.editor.draft.is_empty());
        assert_eq!(profile.editor.bio.as_deref(), Some(""));
        assert!(profile.close_drilldown());
        assert_eq!(profile.tab, Tab::About);
        assert_eq!(profile.user_id(), Some(7));
    }

    #[test]
    fn bio_save_keeps_failed_draft_and_only_accepted_result_returns_to_editor() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut profile = Profile::new(true);
        profile.open(&ctx, 7);
        profile.sync_session(Some(test_session()));
        profile.select_action(&ctx, ProfileAction::EditProfile);
        profile.editor.bio = Some("Original biography".into());
        profile.editor.draft = "Unsaved biography".into();
        profile.editor.saving = true;
        profile.tab = Tab::EditBio;
        assert!(click_profile(&mut profile, &ctx, 700.0, "‹ Back").is_none());
        assert!(profile.close_drilldown());
        assert_eq!(profile.tab, Tab::EditBio);
        assert!(profile.action_notice.is_none());
        profile.tx.send(Event::BioSaved(profile.account_generation, profile.editor.generation, Err("PIN locked".into()))).unwrap();
        profile.poll(&ctx);
        assert!(!profile.editor.saving);
        assert_eq!(profile.tab, Tab::EditBio);
        assert_eq!(profile.editor.bio.as_deref(), Some("Original biography"));
        assert_eq!(profile.editor.draft, "Unsaved biography");
        assert_eq!(profile.editor.error.as_deref(), Some("PIN locked"));
        profile.editor.saving = true;
        profile.tx.send(Event::BioSaved(profile.account_generation, profile.editor.generation, Ok("Server-filtered biography".into()))).unwrap();
        profile.poll(&ctx);
        assert_eq!(profile.tab, Tab::EditProfile);
        assert_eq!(profile.editor.bio.as_deref(), Some("Server-filtered biography"));
        assert!(profile.editor.draft.is_empty() && profile.editor.error.is_none());
        assert_eq!(profile.action_notice.as_deref(), Some("Profile updated."));
    }

    #[test]
    fn display_name_controls_validate_unicode_and_discard_superseded_results() {
        for width in [480.0, 700.0, 1440.0] {
            for theme in [egui::ThemePreference::Dark, egui::ThemePreference::Light] {
                let ctx = egui::Context::default();
                crate::style::install(&ctx);
                ctx.set_theme(theme);
                let mut profile = Profile::new(true);
                profile.open(&ctx, 7);
                profile.sync_session(Some(test_session()));
                profile.select_action(&ctx, ProfileAction::EditProfile);
                profile.editor.bio = Some("Kept biography".into());
                click_profile(&mut profile, &ctx, width, "Test");
                assert_eq!(profile.tab, Tab::EditDisplayName);
                click_profile(&mut profile, &ctx, width, "Clear");
                assert!(!profile.editor.name_valid && profile.editor.name_due.is_none());
                assert_eq!(profile.editor.name_error.as_deref(), Some("Use at least 3 characters."));
                click_profile(&mut profile, &ctx, width, "Test");
                let (_, output) = profile_frame(&mut profile, &ctx, width, vec![egui::Event::Text("名字甲".into())]);
                assert_eq!(profile.editor.name_draft, "名字甲");
                assert!(profile.editor.name_due.is_some() && !profile.editor.name_valid);
                assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == "3/20")));
                let (generation, editor_generation, revision) = (profile.account_generation, profile.editor.generation, profile.editor.name_revision);
                profile.tx.send(Event::NameValidated(generation, editor_generation, revision - 1, Ok(()))).unwrap();
                profile.poll(&ctx);
                assert!(!profile.editor.name_valid);
                profile.editor.name_due = None;
                profile.editor.name_validating = true;
                profile.tx.send(Event::NameValidated(generation, editor_generation, revision, Ok(()))).unwrap();
                profile.tx.send(Event::NameValidated(generation, editor_generation, revision - 1, Err("Old validation failure".into()))).unwrap();
                profile.poll(&ctx);
                assert!(profile.editor.name_valid && profile.editor.name_error.is_none());
                click_profile(&mut profile, &ctx, width, "Clear");
                click_profile(&mut profile, &ctx, width, "Test");
                profile_frame(&mut profile, &ctx, width, vec![egui::Event::Text("甲".repeat(21))]);
                assert_eq!(profile.editor.name_error.as_deref(), Some("Use no more than 20 characters."));
                assert!(!profile.editor.name_valid && profile.editor.name_due.is_none());
                assert!(click_profile(&mut profile, &ctx, width, "Save").is_none());
                assert!(!profile.editor.saving && profile.action_notice.is_none());
                assert!(profile.close_drilldown());
                assert_eq!(profile.tab, Tab::EditProfile);
                assert!(profile.editor.name_draft.is_empty() && profile.editor.name_due.is_none());
                assert_eq!(profile.editor.bio.as_deref(), Some("Kept biography"));
            }
        }
    }

    #[test]
    fn display_name_save_preserves_failed_input_and_updates_shared_account_only_after_acceptance() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let session = test_session();
        let mut profile = Profile::new(true);
        profile.open(&ctx, 7);
        profile.sync_session(Some(session.clone()));
        profile.select_action(&ctx, ProfileAction::EditProfile);
        profile.editor.bio = Some("Kept biography".into());
        click_profile(&mut profile, &ctx, 700.0, "Test");
        profile.editor.name_draft = "Changed Name".into();
        profile.editor.saving = true;
        assert!(click_profile(&mut profile, &ctx, 700.0, "‹ Back").is_none());
        assert!(profile.close_drilldown());
        assert_eq!(profile.tab, Tab::EditDisplayName);
        assert_eq!(session.display_name(), "Test");
        assert!(profile.action_notice.is_none());
        profile.tx.send(Event::NameSaved(profile.account_generation, profile.editor.generation, Err("Display name recently changed".into()))).unwrap();
        profile.poll(&ctx);
        assert_eq!(profile.tab, Tab::EditDisplayName);
        assert_eq!(profile.editor.name_draft, "Changed Name");
        assert_eq!(profile.editor.name_error.as_deref(), Some("Display name recently changed"));
        assert_eq!(session.display_name(), "Test");
        profile.editor.saving = true;
        profile.tx.send(Event::NameSaved(profile.account_generation, profile.editor.generation, Ok("Accepted Name".into()))).unwrap();
        profile.poll(&ctx);
        assert_eq!(profile.tab, Tab::EditProfile);
        assert!(profile.editor.name_draft.is_empty() && profile.editor.name_error.is_none());
        assert_eq!(profile.editor.bio.as_deref(), Some("Kept biography"));
        assert_eq!(profile.action_notice.as_deref(), Some("Display name updated."));
        assert_eq!(session.display_name(), "Accepted Name");
        assert_eq!(session.display(), "Accepted Name (@test)");
        assert!(Arc::ptr_eq(&session, profile.session.as_ref().unwrap()));
        assert_eq!((session.profile.id, session.profile.name.as_str()), (7, "test"));
    }

    #[test]
    fn bio_reads_and_writes_never_survive_an_account_change() {
        let ctx = egui::Context::default();
        let mut profile = Profile::new(true);
        profile.open(&ctx, 7);
        profile.sync_session(Some(test_session()));
        let generation = profile.account_generation;
        profile.tab = Tab::EditBio;
        profile.editor.bio = Some("Private biography".into());
        profile.editor.draft = "Private draft".into();
        profile.editor.saving = true;
        profile.sync_session(None);
        profile.tx.send(Event::Bio(generation, 0, Ok(Identity { id: 7, description: "Old account biography".into(), ..identity() }))).unwrap();
        profile.tx.send(Event::Bio(generation, 0, Err("Old read failure".into()))).unwrap();
        profile.tx.send(Event::BioSaved(generation, 0, Ok("Old saved biography".into()))).unwrap();
        profile.tx.send(Event::BioSaved(generation, 0, Err("Old write failure".into()))).unwrap();
        profile.tx.send(Event::NameValidated(generation, 0, 0, Ok(()))).unwrap();
        profile.tx.send(Event::NameSaved(generation, 0, Ok("Old account name".into()))).unwrap();
        profile.tx.send(Event::NameSaved(generation, 0, Err("Old name failure".into()))).unwrap();
        profile.poll(&ctx);
        assert_eq!(profile.tab, Tab::About);
        assert!(profile.editor.bio.is_none() && profile.editor.draft.is_empty());
        assert!(!profile.editor.saving && !profile.editor.loading);
        assert!(profile.editor.error.is_none() && profile.action_notice.is_none());
        assert!(profile.editor.name_draft.is_empty() && profile.editor.name_due.is_none() && profile.editor.name_error.is_none());
    }

    #[test]
    fn social_pages_keep_server_order_and_reject_late_account_or_list_results() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut profile = Profile::new(true);
        profile.open(&ctx, 1);
        profile.sync_session(Some(test_session()));
        profile.tab = Tab::Creations;
        profile.open_social(SocialList::Followers);
        let generation = profile.people_generation;
        let page = |ids: &[u64], cursor| Ok(PeoplePage {
            data: ids.iter().map(|id| Person { id: *id, name: format!("user{id}"), display_name: format!("Person {id}") }).collect(),
            next_page_cursor: cursor,
        });
        profile.tx.send(Event::People(generation, true, page(&[42, 8], Some("next +/=".into())))).unwrap();
        profile.poll(&ctx);
        profile.tx.send(Event::People(generation, true, page(&[8, 19], None))).unwrap();
        profile.poll(&ctx);
        assert_eq!(profile.people.iter().map(|person| person.id).collect::<Vec<_>>(), [42, 8, 19]);
        assert!(profile.people_cursor.is_none());
        let scroll = profile.scroll_id();
        profile.sync_session(Some(test_session()));
        assert_ne!(scroll, profile.scroll_id());
        profile.tx.send(Event::People(generation, true, page(&[42], Some("old".into())))).unwrap();
        profile.tx.send(Event::PeopleImages(generation, vec![(42, egui::ColorImage::filled([1, 1], egui::Color32::RED))])).unwrap();
        profile.poll(&ctx);
        assert!(profile.people.is_empty());
        assert!(profile.people_textures.is_empty());
        assert!(profile.people_cursor.is_none());
        assert!(!profile.people_requested);
        profile.open_social(SocialList::Following);
        profile.tx.send(Event::People(generation, true, Err("Old account failure".into()))).unwrap();
        profile.poll(&ctx);
        assert!(profile.people_error.is_none());
        profile.identity = Some(identity());
        profile.people_requested = true;
        profile.people_loading = true;
        let (_, output) = profile_frame(&mut profile, &ctx, 700.0, Vec::new());
        let texts = |output: &egui::FullOutput| output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.text()),
            _ => None,
        }).collect::<Vec<_>>().join("\n");
        assert!(!texts(&output).contains("Not following anyone."));
        assert!(profile.busy());
        profile.people_loading = false;
        let (_, output) = profile_frame(&mut profile, &ctx, 700.0, Vec::new());
        assert!(texts(&output).contains("Not following anyone."));
        profile.tx.send(Event::People(profile.people_generation, true, Err("Roblox returned HTTP 403.".into()))).unwrap();
        profile.poll(&ctx);
        let (_, output) = profile_frame(&mut profile, &ctx, 700.0, Vec::new());
        assert!(texts(&output).contains("Roblox returned HTTP 403."));
        assert!(texts(&output).contains("Retry"));
        assert!(!texts(&output).contains("Not following anyone."));
        assert!(profile.close_drilldown());
        assert!(profile.tab == Tab::Creations);
        profile.sync_session(None);
        assert!(profile.session.is_none());
        assert!(profile.people.is_empty());
    }

    #[test]
    fn nested_profile_back_restores_the_social_list_and_its_scroll_position() {
        let ctx = egui::Context::default();
        let mut app = crate::ClientApp::new(&ctx, crate::LaunchOptions { offline: true, ..Default::default() });
        app.account.session = Some(test_session());
        app.go(crate::Page::Connections);
        app.open_profile(&ctx, 1);
        app.profile.identity = Some(identity());
        app.profile.sync_session(app.account.session.clone());
        app.profile.open_social(SocialList::Followers);
        app.profile.people_requested = true;
        app.profile.people = (10..60).map(|id| Person { id, name: format!("user{id}"), display_name: format!("Person {id}") }).collect();
        let original_scroll = app.profile.scroll_id();
        let frame = |app: &mut crate::ClientApp, events| {
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(700.0, 1000.0))),
                events,
                ..Default::default()
            }, |ui| app.render(ui));
            output.textures_delta.clear();
            output
        };
        frame(&mut app, Vec::new());
        frame(&mut app, vec![egui::Event::PointerMoved(egui::pos2(500.0, 700.0)), egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -800.0), modifiers: Default::default(),
            phase: egui::TouchPhase::Move,
        }]);
        for _ in 0..30 { frame(&mut app, Vec::new()); }
        let output = frame(&mut app, Vec::new());
        let (label, position) = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text().starts_with("Person ") && (150.0..850.0).contains(&text.pos.y) => {
                Some((text.galley.text().to_owned(), text.pos + text.galley.size() / 2.0))
            }
            _ => None,
        }).unwrap();
        for pressed in [true, false] {
            frame(&mut app, vec![egui::Event::PointerMoved(position), egui::Event::PointerButton {
                pos: position, button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
            }]);
        }
        assert_eq!(app.profile.user_id(), Some(label.strip_prefix("Person ").unwrap().parse().unwrap()));
        assert_eq!(app.profile_history.len(), 1);
        assert_ne!(app.profile.scroll_id(), original_scroll);
        frame(&mut app, vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default(),
        }]);
        let output = frame(&mut app, Vec::new());
        assert_eq!(app.profile.user_id(), Some(1));
        assert!(app.profile.tab == Tab::People(SocialList::Followers));
        assert_eq!(app.profile.scroll_id(), original_scroll);
        let restored = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos + text.galley.size() / 2.0),
            _ => None,
        }).unwrap();
        assert!((restored.y - position.y).abs() < 1.0, "List moved from {position:?} to {restored:?}");
        assert_eq!(app.profile.people.len(), 50);
        app.open_profile(&ctx, 99);
        app.account.session = None;
        app.poll(&ctx);
        app.back_profile();
        assert_eq!(app.profile.user_id(), Some(1));
        assert!(app.profile.tab == Tab::People(SocialList::Followers));
        assert!(app.profile.people.is_empty());
        assert!(app.profile.session.is_none());
        assert_ne!(app.profile.scroll_id(), original_scroll);
        app.back_profile();
        assert!(app.profile.tab == Tab::About);
        app.back_profile();
        assert_eq!(app.page, crate::Page::Connections);
    }

    #[test]
    fn switching_profiles_disconnects_old_public_data_and_images() {
        let ctx = egui::Context::default();
        let mut profile = Profile::new(true);
        profile.open(&ctx, 1);
        let previous = profile.tx.clone();
        profile.open(&ctx, 156);
        assert!(previous.send(Event::Header(0, Ok(Box::new(snapshot(Some(header(Some(true)))))))).is_err());
        profile.poll(&ctx);
        assert_eq!(profile.user, Some(156));
        assert!(profile.header.is_none());
        assert!(profile.identity.is_none());
        assert!(profile.portrait.is_none());
    }

    #[test]
    fn public_profile_avatar_action_renders_at_all_supported_widths() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut profile = Profile::new(true);
        profile.open(&ctx, 1);
        profile.identity = Some(identity());
        for width in [480.0, 700.0, 1440.0] {
            for theme in [egui::ThemePreference::Dark, egui::ThemePreference::Light] {
                ctx.set_theme(theme);
                assert!(matches!(click_profile(&mut profile, &ctx, width, "View Avatar"), Some(Action::Avatar(1))));
            }
        }
    }

    #[test]
    fn social_counts_open_login_without_claiming_anonymous_lists_are_empty() {
        for width in [480.0, 700.0, 1440.0] {
            for theme in [egui::ThemePreference::Dark, egui::ThemePreference::Light] {
                let ctx = egui::Context::default();
                crate::style::install(&ctx);
                ctx.set_theme(theme);
                let mut profile = Profile::new(true);
                profile.open(&ctx, 1);
                profile.identity = Some(identity());
                profile.header = Some(header(Some(true)));
                for list in SocialList::ALL {
                    let (count, _) = profile.header.as_ref().unwrap().counts.row(list);
                    click_profile(&mut profile, &ctx, width, &format!("{count} {}", list.label()));
                    assert!(profile.tab == Tab::People(list));
                    assert!(!profile.people_requested);
                    let (_, output) = profile_frame(&mut profile, &ctx, width, Vec::new());
                    let text = output.shapes.iter().filter_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) => Some(text.galley.text()),
                        _ => None,
                    }).collect::<Vec<_>>().join("\n");
                    assert!(text.contains(&format!("Log in to view {}.", list.label().to_lowercase())));
                    assert!(!text.contains("No connections."));
                    assert!(!text.contains("No followers."));
                    assert!(!text.contains("Not following anyone."));
                    assert!(matches!(click_profile(&mut profile, &ctx, width, "Log In"), Some(Action::Login)));
                }
            }
        }
    }

    #[test]
    fn platform_header_permissions_and_account_generation_control_real_count_buttons() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut profile = Profile::new(true);
        profile.open(&ctx, 1);
        profile.identity = Some(identity());
        for width in [480.0, 700.0, 1440.0] {
            for theme in [egui::ThemePreference::Dark, egui::ThemePreference::Light] {
                ctx.set_theme(theme);
                profile.header = None;
                for list in SocialList::ALL {
                    click_profile(&mut profile, &ctx, width, &format!("— {}", list.label()));
                    assert_eq!(profile.tab, Tab::About);
                }
                profile.header = Some(header(Some(false)));
                for list in SocialList::ALL {
                    let (count, _) = profile.header.as_ref().unwrap().counts.row(list);
                    click_profile(&mut profile, &ctx, width, &format!("{count} {}", list.label()));
                    assert_eq!(profile.tab, Tab::About);
                }
                profile.header = Some(header(None));
                for list in SocialList::ALL {
                    let (count, _) = profile.header.as_ref().unwrap().counts.row(list);
                    click_profile(&mut profile, &ctx, width, &format!("{count} {}", list.label()));
                    assert_eq!(profile.tab, Tab::People(list));
                    profile.close_drilldown();
                }
            }
        }
        let generation = profile.account_generation;
        profile.sync_session(Some(test_session()));
        assert!(profile.header.is_none());
        assert!(!profile.header_requested);
        profile.header_loading = true;
        profile.tx.send(Event::Header(generation, Ok(Box::new(snapshot(Some(header(Some(true)))))))).unwrap();
        profile.tx.send(Event::Header(generation, Err("Old account error".into()))).unwrap();
        profile.poll(&ctx);
        assert!(profile.header.is_none());
        assert!(profile.header_error.is_none());
        assert!(profile.header_loading);
        let mut current = header(Some(false));
        current.names.primary_name = "Viewer-specific name".into();
        profile.tx.send(Event::Header(profile.account_generation, Ok(Box::new(snapshot(Some(current)))))).unwrap();
        profile.poll(&ctx);
        assert!(!profile.header_loading);
        let (_, output) = profile_frame(&mut profile, &ctx, 700.0, Vec::new());
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.text() == "Viewer-specific name")));
        profile.identity = None;
        profile.errors.push("Roblox returned HTTP 429.".into());
        assert!(matches!(click_profile(&mut profile, &ctx, 700.0, "View Avatar"), Some(Action::Avatar(1))));
        profile.component_ordering.push(Component::Experiences);
        profile.sections.experiences = Some(FeaturedExperiences { experiences: Vec::new() });
        click_profile(&mut profile, &ctx, 700.0, "View All");
        assert_eq!(profile.tab, Tab::Creations);
        profile.tx.send(Event::Creations(profile.creations_generation, false, "Roblox".into(), Ok(CreationPage {
            data: vec![Creation { id: 42, name: "Public experience".into(), description: String::new(), root_place: Some(Place { id: 99 }) }],
            next_page_cursor: None,
        }))).unwrap();
        profile.sync_session(None);
        assert!(profile.header.is_none());
        profile.tx.send(Event::Header(profile.account_generation, Ok(Box::new(snapshot(None))))).unwrap();
        profile.poll(&ctx);
        assert_eq!(profile.header_error.as_deref(), Some("Profile information is unavailable."));
        assert_eq!(profile.creations.games[0].creator, "Roblox");
    }

    #[test]
    fn ordered_components_use_service_presence_and_keep_real_navigation() {
        for width in [480.0, 700.0, 1440.0] {
            for theme in [egui::ThemePreference::Dark, egui::ThemePreference::Light] {
                let ctx = egui::Context::default();
                crate::style::install(&ctx);
                ctx.set_theme(theme);
                let mut profile = Profile::new(true);
                profile.open(&ctx, 1);
                profile.identity = Some(identity());
                let mut platform = snapshot(Some(header(Some(true))));
                platform.component_ordering = vec![Component::Experiences, Component::CurrentlyWearing, Component::UserProfileHeader, Component::About];
                platform.components.about = Some(serde_json::from_value(serde_json::json!({
                    "description": "Biography from ProfilePlatform", "joinDateTime": "2006-02-27T21:06:40.3Z"
                })).unwrap());
                platform.components.currently_wearing = Some(CurrentlyWearing { assets: vec![ItemRef { asset_id: 607702162, item_type: ItemType::Asset }] });
                platform.components.experiences = Some(FeaturedExperiences {
                    experiences: catalog::test_experiences().iter().map(|game| UniverseRef { universe_id: game.universe_id }).collect(),
                });
                profile.tx.send(Event::Header(0, Ok(Box::new(platform)))).unwrap();
                profile.poll(&ctx);
                profile.wearing.requested = true;
                profile.wearing.items = serde_json::from_value(serde_json::json!([
                    {"id":607702162,"itemType":"Asset","name":"Roblox Baseball Cap","price":0}
                ])).unwrap();
                profile.featured_requested = true;
                profile.featured.games = catalog::test_experiences();
                let overview = profile.scroll_id();
                profile_frame(&mut profile, &ctx, width, Vec::new());
                let (_, output) = profile_frame(&mut profile, &ctx, width, Vec::new());
                let position = |label| output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos.y),
                    _ => None,
                }).unwrap_or_else(|| panic!("Missing component text: {label} at {width}"));
                assert!(position("Experiences") < position("Currently Wearing"));
                assert!(position("Currently Wearing") < position("Roblox"));
                assert!(position("Roblox") < position("Biography from ProfilePlatform"));
                click_profile(&mut profile, &ctx, width, "More");
                assert_eq!(profile.tab, Tab::AboutDetails);
                let (_, about) = profile_frame(&mut profile, &ctx, width, Vec::new());
                assert!(about.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == "Joined in 2006")));
                assert!(profile.close_drilldown());
                assert_eq!(profile.scroll_id(), overview);
                assert!(matches!(click_profile(&mut profile, &ctx, width, "Blox Fruits"), Some(Action::Experience(994732206))));
                click_profile(&mut profile, &ctx, width, "View All");
                assert_eq!(profile.tab, Tab::Creations);
                assert_ne!(profile.scroll_id(), overview);
                assert!(profile.close_drilldown());
                assert_eq!(profile.scroll_id(), overview);
                assert_eq!(profile.featured.games.len(), catalog::test_experiences().len());
                profile.sections.about = None;
                profile.sections.currently_wearing = None;
                profile.sections.experiences = None;
                let (_, output) = profile_frame(&mut profile, &ctx, width, Vec::new());
                let labels: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) => Some(text.galley.text()), _ => None,
                }).collect();
                assert!(!labels.contains(&"About"));
                assert!(!labels.contains(&"Public Users biography"));
                assert!(!labels.contains(&"Currently Wearing"));
                assert!(!labels.contains(&"Experiences"));
                assert!(!labels.contains(&"No experiences to display."));
            }
        }
    }

    #[test]
    fn supplementary_components_preserve_essential_data_and_isolate_failures_and_accounts() {
        for fails in [false, true] {
            let ctx = egui::Context::default();
            crate::style::install(&ctx);
            let mut profile = Profile::new(true);
            profile.open(&ctx, 1);
            profile.header_loading = true;
            profile.body_loading = true;
            let mut essential = snapshot(Some(header(Some(true))));
            essential.components.currently_wearing = Some(CurrentlyWearing { assets: Vec::new() });
            profile.tx.send(Event::Header(0, Ok(Box::new(essential)))).unwrap();
            profile.poll(&ctx);
            assert!(!profile.header_loading);
            assert!(profile.body_loading && profile.busy());
            let supplement = || crate::diagnostics::decode::<Platform>(serde_json::json!({
                "componentOrdering":["UserProfileHeader", "About", "CurrentlyWearing"],
                "components":{"UserProfileHeader":null,"CurrentlyWearing":null,"About":{"description":"Supplementary biography"}}
            }), PLATFORM_URL).unwrap();
            let result = match fails { true => Err("Roblox returned HTTP 429.".into()), false => Ok(Box::new(supplement())) };
            profile.tx.send(Event::Supplement(0, result)).unwrap();
            profile.poll(&ctx);
            assert!(!profile.body_loading);
            assert_eq!(profile.header.as_ref().unwrap().names.username, "Roblox");
            assert!(profile.sections.currently_wearing.is_some());
            assert!(profile.header_error.is_none());
            assert_eq!(profile.body_error.is_some(), fails);
            let (_, output) = profile_frame(&mut profile, &ctx, 700.0, Vec::new());
            assert_eq!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Text(text) if text.galley.text() == "Retry details")), fails);
            if !fails {
                click_profile(&mut profile, &ctx, 700.0, "More");
                assert_eq!(profile.tab, Tab::AboutDetails);
            }
            profile.sync_session(Some(test_session()));
            profile.tx.send(Event::Supplement(0, Ok(Box::new(supplement())))).unwrap();
            profile.tx.send(Event::Supplement(0, Err("Old supplemental failure".into()))).unwrap();
            profile.poll(&ctx);
            assert!(profile.sections.about.is_none());
            assert!(profile.body_error.is_none());
            assert!(!profile.body_loading);
        }
    }

    #[test]
    fn about_more_back_and_account_change_keep_real_navigation_boundaries() {
        let ctx = egui::Context::default();
        let mut app = crate::ClientApp::new(&ctx, crate::LaunchOptions { offline: true, ..Default::default() });
        app.open_profile(&ctx, 1);
        app.profile.header = Some(header(Some(true)));
        app.profile.component_ordering = vec![Component::UserProfileHeader, Component::About, Component::Experiences];
        app.profile.sections.about = Some(serde_json::from_value(serde_json::json!({
            "name":"Roblox", "description":"A full biography line.\n".repeat(40),
            "nameHistory":["EarlierName"], "joinDateTime":"2006-02-27"
        })).unwrap());
        app.profile.sections.experiences = Some(FeaturedExperiences { experiences: vec![UniverseRef { universe_id: 1686885941 }] });
        app.profile.featured_requested = true;
        app.profile.featured.games = catalog::test_experiences();
        let frame = |app: &mut crate::ClientApp, events| {
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(700.0, 500.0))),
                events, ..Default::default()
            }, |ui| app.render(ui));
            output.textures_delta.clear();
            assert!(output.platform_output.commands.iter().all(|command| !matches!(command, egui::OutputCommand::OpenUrl(_))));
            output
        };
        frame(&mut app, Vec::new());
        frame(&mut app, vec![egui::Event::PointerMoved(egui::pos2(600.0, 450.0)), egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -100.0), modifiers: Default::default(), phase: egui::TouchPhase::Move,
        }]);
        for _ in 0..30 { frame(&mut app, Vec::new()); }
        let output = frame(&mut app, Vec::new());
        let more_position = |output: &egui::FullOutput| output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "More" && text.pos.x > 90.0 => Some(text.pos + text.galley.size() / 2.0), _ => None,
        }).unwrap();
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.text().starts_with("A full biography line.") && text.galley.rows.len() == 2)));
        let position = more_position(&output);
        let main_scroll = app.profile.scroll_id();
        for pressed in [true, false] {
            frame(&mut app, vec![egui::Event::PointerMoved(position), egui::Event::PointerButton {
                pos: position, button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
            }]);
        }
        assert_eq!(app.profile.tab, Tab::AboutDetails);
        assert_ne!(app.profile.scroll_id(), main_scroll);
        let output = frame(&mut app, Vec::new());
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == "About Roblox")));
        frame(&mut app, vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default(),
        }]);
        let output = frame(&mut app, Vec::new());
        assert!(app.page == crate::Page::Profile);
        assert_eq!(app.profile.tab, Tab::About);
        assert_eq!(app.profile.scroll_id(), main_scroll);
        assert!((more_position(&output).y - position.y).abs() < 1.0);
        app.profile.tab = Tab::AboutDetails;
        let generation = app.profile.account_generation;
        app.account.session = Some(test_session());
        app.poll(&ctx);
        let mut old = snapshot(None);
        old.components.about = Some(serde_json::from_value(serde_json::json!({"description":"Old viewer biography"})).unwrap());
        app.profile.tx.send(Event::Header(generation, Ok(Box::new(old)))).unwrap();
        app.poll(&ctx);
        let output = frame(&mut app, Vec::new());
        let labels = output.shapes.iter().filter_map(|shape| match &shape.shape { egui::Shape::Text(text) => Some(text.galley.text()), _ => None }).collect::<Vec<_>>();
        assert!(labels.contains(&"About information is unavailable."));
        assert!(!labels.contains(&"No bio yet."));
        assert!(!labels.contains(&"Old viewer biography"));
    }

    #[test]
    fn about_preserves_source_order_absence_and_noninteractive_social_targets() {
        for width in [480.0, 700.0, 1440.0] {
            for theme in [egui::ThemePreference::Dark, egui::ThemePreference::Light] {
                let ctx = egui::Context::default();
                crate::style::install(&ctx);
                ctx.set_theme(theme);
                let mut profile = Profile::new(true);
                profile.open(&ctx, 1);
                profile.component_ordering = vec![Component::About];
                profile.tab = Tab::AboutDetails;
                for payload in [serde_json::json!({}), serde_json::json!({
                    "description": "A long biography with multiple lines\nA second line with Unicode 名稱.",
                    "socialLinks": {"youtube":{"target":"Video channel"}, "facebook":{"target":"Community page"},
                        "x":{"target":"Public handle"}, "twitch":{"target":null}, "guilded":{},
                        "unknown":{"target":"Not a supported platform"}},
                    "nameHistory":["EarlierName", "AnotherName"], "joinDateTime":"2012-01-01T00:00:00Z"
                }), serde_json::json!({"socialLinks":{}, "nameHistory":[], "joinDateTime":"invalid"})] {
                    profile.sections.about = Some(crate::diagnostics::decode(payload, PLATFORM_URL).unwrap());
                    profile_frame(&mut profile, &ctx, width, Vec::new());
                    let (_, output) = profile_frame(&mut profile, &ctx, width, Vec::new());
                    let labels = output.shapes.iter().filter_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) => Some(text.galley.text()), _ => None,
                    }).collect::<Vec<_>>();
                    let position = |text| labels.iter().position(|label| *label == text).unwrap();
                    assert!(position("About") < position("Social Links"));
                    assert!(position("Social Links") < position("Previous Names"));
                    let about = profile.sections.about.as_ref().unwrap();
                    if about.description.is_some() {
                        assert!(position("Facebook: Community page") < position("X: Public handle"));
                        assert!(position("X: Public handle") < position("YouTube: Video channel"));
                        assert!(labels.contains(&"EarlierName, AnotherName"));
                        assert!(position("Previous Names") < position("Statistics"));
                        assert!(labels.contains(&"Joined in 2012"));
                        assert!(!labels.iter().any(|label| label.contains("Not a supported platform")));
                        assert!(click_profile(&mut profile, &ctx, width, "Facebook: Community page").is_none());
                        continue;
                    }
                    assert!(labels.contains(&"No bio yet."));
                    assert!(labels.contains(&"No previous names."));
                    assert_eq!(labels.contains(&"No social links."), about.social_links.is_none());
                    assert!(!labels.contains(&"Statistics"));
                }
                profile.sections.about = None;
                let (_, output) = profile_frame(&mut profile, &ctx, width, Vec::new());
                assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
                    egui::Shape::Text(text) if text.galley.text() == "Previous Names")));
            }
        }
    }

    #[test]
    fn viewer_content_and_item_images_reject_old_account_results() {
        let ctx = egui::Context::default();
        let mut profile = Profile::new(true);
        profile.open(&ctx, 1);
        let generation = profile.account_generation;
        profile.component_ordering = vec![Component::About];
        profile.sections.about = Some(serde_json::from_value(serde_json::json!({"description": "Old viewer biography"})).unwrap());
        profile.wearing.requested = true;
        profile.wearing.loading = true;
        profile.featured_requested = true;
        profile.featured_loading = true;
        profile.featured.games = catalog::test_experiences();
        profile.item_images_loading = 1;
        let key = crate::avatar_api::ImageKey::Asset(607702162);
        profile.item_images_requested.insert(key);
        profile.offline = false;
        profile.request_item_images(&ctx, vec![crate::avatar_api::ImageKey::Bundle(311)]);
        assert!(!profile.item_images_requested.contains(&crate::avatar_api::ImageKey::Bundle(311)));
        assert_eq!(profile.item_images_loading, 1);
        profile.offline = true;
        profile.sync_session(Some(test_session()));
        for result in [Ok(Vec::new()), Err("Old wearing failure".into())] {
            profile.tx.send(Event::Wearing(generation, 0, result)).unwrap();
        }
        profile.tx.send(Event::Featured(generation, 0, Ok(catalog::test_experiences()))).unwrap();
        profile.tx.send(Event::Featured(generation, 0, Err("Old experiences failure".into()))).unwrap();
        profile.tx.send(Event::ItemImages(generation, Ok(vec![(key, egui::ColorImage::filled([1, 1], egui::Color32::RED))]))).unwrap();
        profile.tx.send(Event::ItemImages(generation, Err("Old image failure".into()))).unwrap();
        profile.poll(&ctx);
        assert!(profile.component_ordering.is_empty());
        assert!(profile.sections.about.is_none());
        assert!(profile.wearing.items.is_empty() && !profile.wearing.loading && !profile.wearing.requested);
        assert!(profile.wearing.error.is_none());
        assert!(profile.featured.games.is_empty() && !profile.featured_loading && !profile.featured_requested);
        assert!(profile.featured_error.is_none());
        assert!(profile.item_images.is_empty() && profile.item_images_requested.is_empty());
        assert_eq!(profile.item_images_loading, 0);
        assert!(profile.item_images_error.is_none());
        profile.item_images_loading = 1;
        profile.tx.send(Event::ItemImages(profile.account_generation, Ok(vec![(key, egui::ColorImage::filled([1, 1], egui::Color32::GREEN))]))).unwrap();
        profile.poll(&ctx);
        assert!(profile.item_images.contains_key(&key));
        assert_eq!(profile.item_images_loading, 0);
        profile.clear_platform();
        assert!(profile.item_images.is_empty());
        assert!(profile.account_generation > generation);
        profile_frame(&mut profile, &ctx, 700.0, Vec::new());
    }

    #[test]
    fn service_actions_preserve_order_and_offer_login_without_claiming_success() {
        for width in [480.0, 700.0, 1440.0] {
            let ctx = egui::Context::default();
            crate::style::install(&ctx);
            let mut profile = Profile::new(false);
            profile.user = Some(1);
            profile.header = Some(header(Some(false)));
            profile.component_ordering = vec![Component::UserProfileHeader, Component::Actions];
            profile.sections.actions = Some(crate::diagnostics::decode(serde_json::json!({
                "buttons":[{"type":"AddFriend"},{"type":"PendingFriendRequest"},{"type":"CannotAddFriend"},{"type":"UnknownFutureAction"}],
                "contextual":["Follow","Unfollow","Block","Report"]
            }), PLATFORM_URL).unwrap());
            profile_frame(&mut profile, &ctx, width, Vec::new());
            let (_, output) = profile_frame(&mut profile, &ctx, width, Vec::new());
            let labels: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text()), _ => None,
            }).collect();
            assert!(labels.contains(&"Pending"));
            assert!(!labels.contains(&"Follow") && !labels.contains(&"Unfollow"));
            assert!(matches!(click_profile(&mut profile, &ctx, width, "Connect"), Some(Action::Login)));
            assert!(profile.writing.is_none() && profile.action_notice.is_none());
            assert!(click_profile(&mut profile, &ctx, width, "Pending").is_none());
            click_profile(&mut profile, &ctx, width, "More actions");
            assert!(matches!(click_profile(&mut profile, &ctx, width, "Block"), Some(Action::Login)));
            assert!(profile.confirm.is_none() && profile.writing.is_none());
            profile.writing = Some(ProfileAction::AddFriend);
            assert!(click_profile(&mut profile, &ctx, width, "Connect").is_none());
            assert!(click_profile(&mut profile, &ctx, width, "Refresh").is_none());
            assert_eq!(profile.writing, Some(ProfileAction::AddFriend));
            assert!(profile.action_notice.is_none());
        }
    }

    #[test]
    fn own_avatar_action_is_not_duplicated_or_lost_in_profile_drilldowns() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut profile = Profile::new(false);
        profile.user = Some(7);
        profile.sync_session(Some(test_session()));
        let mut own_header = header(Some(false));
        own_header.user_id = 7;
        own_header.names = Names { primary_name: "Test".into(), username: "test".into() };
        profile.header = Some(own_header);
        profile.component_ordering = vec![Component::UserProfileHeader, Component::Actions];
        profile.sections.actions = Some(serde_json::from_value(serde_json::json!({"buttons":[{"type":"EditAvatar"}],"contextual":[]})).unwrap());
        profile.creations_requested = true;
        profile.people_requested = true;
        for tab in [Tab::About, Tab::Creations, Tab::People(SocialList::Following)] {
            profile.tab = tab;
            profile_frame(&mut profile, &ctx, 700.0, Vec::new());
            let (_, output) = profile_frame(&mut profile, &ctx, 700.0, Vec::new());
            assert_eq!(output.shapes.iter().filter(|shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == "Edit Avatar")).count(), 1);
            assert!(matches!(click_profile(&mut profile, &ctx, 700.0, "Edit Avatar"), Some(Action::Avatar(7))));
            assert!(profile.writing.is_none());
        }
        profile.tab = Tab::About;
        profile.component_ordering.clear();
        profile_frame(&mut profile, &ctx, 700.0, Vec::new());
        assert!(matches!(click_profile(&mut profile, &ctx, 700.0, "Edit Avatar"), Some(Action::Avatar(7))));
    }
    #[cfg(not(target_os = "android"))]
    #[test]
    fn report_routes_internally_and_back_and_account_switch_preserve_profile_navigation() {
        use crate::tests::{click_text, frame};
        let ctx = egui::Context::default();
        let mut app = crate::ClientApp::new(&ctx, crate::LaunchOptions { offline: true, ..Default::default() });
        app.account.session = Some(test_session());
        app.open_profile(&ctx, 1);
        app.profile.sync_session(app.account.session.clone());
        app.profile.offline = false;
        app.profile.header_requested = true;
        app.profile.header = Some(header(Some(false)));
        app.profile.component_ordering = vec![Component::Actions];
        app.profile.sections.actions = Some(serde_json::from_value(serde_json::json!({"buttons":[],"contextual":["Report"]})).unwrap());
        let scroll = app.profile.scroll_id();
        frame(&mut app, &ctx, 1440.0);
        click_text(&mut app, &ctx, "More actions");
        click_text(&mut app, &ctx, "Report");
        assert_eq!(app.page, crate::Page::Report);
        assert!(Arc::ptr_eq(&app.web_report.as_ref().unwrap().session, app.account.session.as_ref().unwrap()));
        assert!(app.profile.writing.is_none() && app.profile.action_notice.is_none());
        click_text(&mut app, &ctx, "‹ Back");
        assert_eq!(app.page, crate::Page::Profile);
        assert!(app.web_report.is_none());
        assert_eq!(app.profile.scroll_id(), scroll);
        click_text(&mut app, &ctx, "More actions");
        click_text(&mut app, &ctx, "Report");
        app.profile.offline = true;
        app.account.session = None;
        frame(&mut app, &ctx, 700.0);
        assert_eq!(app.page, crate::Page::Profile);
        assert!(app.web_report.is_none());
        app.profile.header = Some(header(Some(false)));
        app.profile.component_ordering = vec![Component::Actions];
        app.profile.sections.actions = Some(serde_json::from_value(serde_json::json!({"buttons":[],"contextual":["Report"]})).unwrap());
        assert!(matches!(app.profile.select_action(&ctx, ProfileAction::Report), Some(Action::Login)));
    }


    #[test]
    fn block_confirmation_cancel_and_escape_never_send_a_mutation() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut profile = Profile::new(false);
        profile.user = Some(1);
        profile.sync_session(Some(test_session()));
        profile.header = Some(header(Some(false)));
        profile.component_ordering = vec![Component::Actions];
        profile.sections.actions = Some(serde_json::from_value(serde_json::json!({"buttons":[],"contextual":[["Block","Report"]]})).unwrap());
        profile_frame(&mut profile, &ctx, 700.0, Vec::new());
        click_profile(&mut profile, &ctx, 700.0, "More actions");
        click_profile(&mut profile, &ctx, 700.0, "Block");
        assert_eq!(profile.confirm, Some(ProfileAction::Block));
        assert!(profile.writing.is_none() && profile.action_notice.is_none());
        click_profile(&mut profile, &ctx, 700.0, "Cancel");
        assert!(profile.confirm.is_none() && profile.writing.is_none());
        profile.select_action(&ctx, ProfileAction::Block);
        assert!(profile.close_dialog());
        assert!(!profile.close_dialog());
        assert!(profile.writing.is_none() && profile.action_notice.is_none());
        profile.select_action(&ctx, ProfileAction::Block);
        profile.sync_session(None);
        assert!(profile.confirm.is_none() && profile.writing.is_none());
    }

    #[test]
    fn escape_closes_profile_confirmation_before_leaving_the_profile() {
        let ctx = egui::Context::default();
        let mut app = crate::ClientApp::new(&ctx, crate::LaunchOptions { offline: true, ..Default::default() });
        app.go(crate::Page::Connections);
        app.open_profile(&ctx, 1);
        app.profile.identity = Some(identity());
        app.profile.confirm = Some(ProfileAction::Block);
        let frame = |app: &mut crate::ClientApp, events| {
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(700.0, 600.0))),
                events, ..Default::default()
            }, |ui| app.render(ui));
            output.textures_delta.clear();
        };
        frame(&mut app, Vec::new());
        let escape = |pressed| vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed, repeat: false, modifiers: Default::default(),
        }];
        frame(&mut app, escape(true));
        assert!(app.page == crate::Page::Profile);
        assert!(app.profile.confirm.is_none() && app.profile.writing.is_none());
        frame(&mut app, escape(false));
        frame(&mut app, escape(true));
        assert!(app.page == crate::Page::Connections);
    }

    #[test]
    fn mutation_results_never_outlive_their_viewer_or_report_early_success() {
        let ctx = egui::Context::default();
        let mut profile = Profile::new(true);
        profile.open(&ctx, 1);
        profile.writing = Some(ProfileAction::AddFriend);
        profile.confirm = Some(ProfileAction::Block);
        let generation = profile.account_generation;
        assert!(profile.action_notice.is_none());
        profile.sync_session(Some(test_session()));
        for result in [Ok(()), Err("Old mutation failure".into())] {
            profile.tx.send(Event::Mutation(generation, ProfileAction::AddFriend, result)).unwrap();
        }
        profile.poll(&ctx);
        assert!(profile.confirm.is_none() && profile.writing.is_none());
        assert!(profile.action_error.is_none() && profile.action_notice.is_none());
        profile.writing = Some(ProfileAction::AddFriend);
        profile.tx.send(Event::Mutation(profile.account_generation, ProfileAction::AddFriend, Err("Roblox rejected this request (HTTP 429).".into()))).unwrap();
        profile.poll(&ctx);
        assert!(profile.writing.is_none() && profile.action_notice.is_none());
        assert_eq!(profile.action_error.as_deref(), Some("Roblox rejected this request (HTTP 429)."));
        profile.action_error = None;
        profile.writing = Some(ProfileAction::AcceptFriendRequest);
        profile.tx.send(Event::Mutation(profile.account_generation, ProfileAction::AcceptFriendRequest, Ok(()))).unwrap();
        profile.poll(&ctx);
        assert!(profile.writing.is_none() && profile.action_error.is_none());
        assert_eq!(profile.action_notice.as_deref(), Some("Connection request accepted."));
        profile.sync_session(None);
        assert!(profile.action_notice.is_none());
    }

    fn catalog_fixture() -> Vec<Item> {
        let response: serde_json::Value = serde_json::from_str(include_str!("../tests/fixtures/profile-catalog-items.json")).unwrap();
        serde_json::from_value(response["data"].clone()).unwrap()
    }

    #[test]
    fn item_favorite_controls_require_login_or_known_state_at_each_layout_and_theme() {
        for width in [480.0, 700.0, 1440.0] {
            for dark in [true, false] {
                let ctx = egui::Context::default();
                crate::style::install(&ctx);
                ctx.set_visuals(match dark { true => egui::Visuals::dark(), false => egui::Visuals::light() });
                let mut profile = Profile::new(true);
                profile.user = Some(1);
                profile.wearing.items = catalog_fixture();
                profile.open_item(&ctx, ItemType::Asset, 607702162);
                let key = (ItemType::Asset, 607702162);
                profile.item_images_requested.insert(profile.item.as_ref().unwrap().image_key());
                profile.offline = false;
                assert!(matches!(click_profile(&mut profile, &ctx, width, "Favorite"), Some(Action::Login)));
                assert!(profile.item_favorites.is_empty());
                profile.session = Some(test_session());
                profile.item_favorites.insert(key, ItemFavorite { error: Some("Could not read favorite status.".into()), ..Default::default() });
                assert!(click_profile(&mut profile, &ctx, width, "Favorite").is_none());
                assert!(profile.item_favorites[&key].value.is_none() && !profile.item_favorites[&key].loading);
                profile.item_favorites.insert(key, ItemFavorite { value: Some(true), loading: true, writing: true, error: None });
                assert!(click_profile(&mut profile, &ctx, width, "Favorited").is_none());
                assert!(click_profile(&mut profile, &ctx, width, "Refresh").is_none());
                assert_eq!(profile.item_favorites[&key].value, Some(true));
                profile.offline = true;
                profile.item_favorites.get_mut(&key).unwrap().loading = false;
                profile.item_favorites.get_mut(&key).unwrap().writing = false;
                assert!(click_profile(&mut profile, &ctx, width, "Favorited").is_none());
                assert!(!profile.item_favorites[&key].writing);
                let (_, output) = profile_frame(&mut profile, &ctx, width, Vec::new());
                for shape in output.shapes {
                    if let egui::Shape::Text(text) = shape.shape {
                        assert!(text.pos.x + text.galley.size().x <= width + 1.0, "Favorite text overflows {width}: {}", text.galley.text());
                    }
                }
            }
        }
    }

    #[test]
    fn item_favorite_guest_button_supports_tab_and_enter_without_querying_a_user() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut profile = Profile::new(true);
        profile.wearing.items = catalog_fixture();
        profile.open_item(&ctx, ItemType::Asset, 607702162);
        profile.item_images_requested.insert(profile.item.as_ref().unwrap().image_key());
        profile.offline = false;
        profile_frame(&mut profile, &ctx, 1440.0, Vec::new());
        for _ in 0..4 {
            profile_frame(&mut profile, &ctx, 1440.0, vec![egui::Event::Key {
                key: egui::Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: Default::default(),
            }, egui::Event::Key {
                key: egui::Key::Tab, physical_key: None, pressed: false, repeat: false, modifiers: Default::default(),
            }]);
        }
        let (action, _) = profile_frame(&mut profile, &ctx, 1440.0, vec![egui::Event::Key {
            key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default(),
        }]);
        assert!(matches!(action, Some(Action::Login)));
        assert!(profile.item_favorites.is_empty());
    }

    #[test]
    fn item_favorite_only_accepted_writes_update_state_and_matching_cached_counts() {
        let ctx = egui::Context::default();
        let mut profile = Profile::new(true);
        profile.wearing.items = catalog_fixture();
        profile.open_item(&ctx, ItemType::Asset, 607702162);
        let key = (ItemType::Asset, 607702162);
        let count = profile.item.as_ref().unwrap().favorite_count.unwrap();
        let bundle_count = profile.wearing.items.iter().find(|item| item.item_type == ItemType::Bundle).unwrap().favorite_count;
        profile.item_favorites.insert(key, ItemFavorite { loading: true, ..Default::default() });
        profile.tx.send(Event::ItemFavorite(profile.account_generation, key, Err("Roblox rejected this request (HTTP 404).".into()))).unwrap();
        profile.poll(&ctx);
        assert!(profile.item_favorites[&key].value.is_none());
        assert!(profile.item_favorites[&key].error.as_deref().unwrap().contains("404"));
        assert_eq!(profile.item.as_ref().unwrap().favorite_count, Some(count));
        profile.item_favorites.insert(key, ItemFavorite { value: Some(false), loading: true, writing: true, error: None });
        profile.tx.send(Event::ItemFavorite(profile.account_generation, key, Err("Roblox requires additional verification.".into()))).unwrap();
        profile.poll(&ctx);
        assert_eq!(profile.item_favorites[&key].value, Some(false));
        assert!(!profile.item_favorites[&key].loading && !profile.item_favorites[&key].writing);
        assert!(profile.item_favorites[&key].error.is_some());
        assert_eq!(profile.item.as_ref().unwrap().favorite_count, Some(count));
        for (value, expected) in [(true, count + 1), (false, count)] {
            let previous = profile.item_favorites[&key].value;
            profile.item_favorites.insert(key, ItemFavorite { value: previous, loading: true, writing: true, error: None });
            profile.tx.send(Event::ItemFavorite(profile.account_generation, key, Ok(value))).unwrap();
            profile.poll(&ctx);
            assert_eq!(profile.item_favorites[&key].value, Some(value));
            assert!(profile.item_favorites[&key].error.is_none());
            assert_eq!(profile.item.as_ref().unwrap().favorite_count, Some(expected));
            assert_eq!(profile.wearing.items.iter().find(|item| item.id == key.1).unwrap().favorite_count, Some(expected));
            assert_eq!(profile.wearing.items.iter().find(|item| item.item_type == ItemType::Bundle).unwrap().favorite_count, bundle_count);
        }
        profile.item_favorites.get_mut(&key).unwrap().loading = true;
        profile.tx.send(Event::ItemFavorite(profile.account_generation, key, Ok(true))).unwrap();
        profile.poll(&ctx);
        assert_eq!(profile.item_favorites[&key].value, Some(true));
        assert_eq!(profile.item.as_ref().unwrap().favorite_count, Some(count));
    }

    #[test]
    fn item_unfavorite_keeps_missing_counts_unknown_and_zero_counts_nonnegative() {
        let ctx = egui::Context::default();
        for count in [None, Some(0)] {
            let mut profile = Profile::new(true);
            profile.wearing.items = catalog_fixture();
            profile.open_item(&ctx, ItemType::Asset, 607702162);
            let key = (ItemType::Asset, 607702162);
            profile.item.as_mut().unwrap().favorite_count = count;
            profile.item_favorites.insert(key, ItemFavorite { value: Some(true), loading: true, writing: true, error: None });
            profile.tx.send(Event::ItemFavorite(profile.account_generation, key, Ok(false))).unwrap();
            profile.poll(&ctx);
            assert_eq!(profile.item.as_ref().unwrap().favorite_count, count);
            assert_eq!(profile.item_favorites[&key].value, Some(false));
        }
    }

    #[test]
    fn item_favorite_parent_results_survive_child_navigation_but_not_account_changes() {
        let ctx = egui::Context::default();
        let mut profile = Profile::new(true);
        profile.wearing.items = catalog_fixture();
        profile.open_item(&ctx, ItemType::Bundle, 192);
        let key = (ItemType::Bundle, 192);
        let count = profile.item.as_ref().unwrap().favorite_count.unwrap();
        profile.item_favorites.insert(key, ItemFavorite { value: Some(false), loading: true, writing: true, error: None });
        profile.open_item(&ctx, ItemType::Asset, 139607570);
        profile.tx.send(Event::ItemFavorite(profile.account_generation, key, Ok(true))).unwrap();
        profile.poll(&ctx);
        assert_eq!(profile.tab, Tab::Item(ItemType::Asset, 139607570));
        assert!(profile.close_drilldown());
        assert_eq!(profile.item.as_ref().unwrap().favorite_count, Some(count + 1));
        assert_eq!(profile.item_favorites[&key].value, Some(true));
        let generation = profile.account_generation;
        profile.sync_session(Some(test_session()));
        for result in [Ok(false), Err("Old favorite failure".into())] {
            profile.tx.send(Event::ItemFavorite(generation, key, result)).unwrap();
        }
        profile.poll(&ctx);
        assert!(profile.item_favorites.is_empty() && profile.item_history.is_empty());
        assert!(profile.item.is_none());
        assert_eq!(profile.tab, Tab::About);
        assert_eq!(ItemType::Asset.favorite_url(7, 192), "https://catalog.roblox.com/v1/favorites/users/7/assets/192/favorite");
        assert_eq!(ItemType::Bundle.favorite_url(7, 192), "https://catalog.roblox.com/v1/favorites/users/7/bundles/192/favorite");
    }

    #[test]
    fn item_controls_restore_bundle_and_main_scroll_at_both_layouts_and_themes() {
        for width in [480.0, 700.0, 1440.0] {
            for dark in [true, false] {
                let ctx = egui::Context::default();
                crate::style::install(&ctx);
                ctx.set_visuals(match dark { true => egui::Visuals::dark(), false => egui::Visuals::light() });
                let mut profile = Profile::new(true);
                profile.user = Some(1);
                profile.identity = Some(identity());
                profile.component_ordering = vec![Component::CurrentlyWearing];
                profile.wearing.requested = true;
                profile.wearing.items = catalog_fixture();
                profile.sections.currently_wearing = Some(CurrentlyWearing {
                    assets: profile.wearing.items.iter().map(|item| ItemRef { asset_id: item.id, item_type: item.item_type }).collect(),
                });
                let main_scroll = profile.scroll_id();
                click_profile(&mut profile, &ctx, width, "Korblox Deathspeaker");
                assert_eq!(profile.tab, Tab::Item(ItemType::Bundle, 192));
                let bundle_scroll = profile.scroll_id();
                assert_ne!(main_scroll, bundle_scroll);
                let (_, output) = profile_frame(&mut profile, &ctx, width, Vec::new());
                for shape in &output.shapes {
                    if let egui::Shape::Text(text) = &shape.shape {
                        assert!(text.pos.x + text.galley.size().x <= width + 1.0, "Item text overflows {width}: {}", text.galley.text());
                    }
                }
                let text = output.shapes.iter().filter_map(|shape| match &shape.shape { egui::Shape::Text(text) => Some(text.galley.text()), _ => None }).collect::<Vec<_>>();
                assert!(text.contains(&"Included Items") && text.contains(&"R$ 17000"));
                assert!(!text.contains(&"UserOutfit") && !text.contains(&"Buy"));
                assert!(matches!(click_profile(&mut profile, &ctx, width, "Roblox"), Some(Action::Profile(1))));
                click_profile(&mut profile, &ctx, width, "Korblox Deathspeaker Left Arm");
                assert_eq!(profile.tab, Tab::Item(ItemType::Asset, 139607570));
                let revision = profile.item_revision;
                assert!(profile.close_drilldown());
                assert_eq!(profile.scroll_id(), bundle_scroll);
                assert_eq!(profile.item.as_ref().unwrap().id, 192);
                profile.tx.send(Event::Item(revision, Err("Old child error".into()))).unwrap();
                profile.poll(&ctx);
                assert!(profile.item_error.is_none());
                assert!(profile.close_drilldown());
                assert_eq!(profile.tab, Tab::About);
                assert_eq!(profile.scroll_id(), main_scroll);
                click_profile(&mut profile, &ctx, width, "Roblox Baseball Cap");
                let (_, output) = profile_frame(&mut profile, &ctx, width, Vec::new());
                assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == "Powering Imagination!")));
            }
        }
    }

    #[test]
    fn worn_item_cards_support_keyboard_focus_and_enter() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut profile = Profile::new(true);
        profile.user = Some(1);
        profile.component_ordering = vec![Component::CurrentlyWearing];
        profile.sections.currently_wearing = Some(CurrentlyWearing { assets: vec![ItemRef { asset_id: 192, item_type: ItemType::Bundle }] });
        profile.wearing.requested = true;
        profile.wearing.items = catalog_fixture();
        profile_frame(&mut profile, &ctx, 700.0, Vec::new());
        for key in [egui::Key::Tab, egui::Key::Tab, egui::Key::Enter] {
            profile_frame(&mut profile, &ctx, 700.0, vec![egui::Event::Key {
                key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default(),
            }, egui::Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers: Default::default() }]);
        }
        assert_eq!(profile.tab, Tab::Item(ItemType::Bundle, 192));
    }

    #[test]
    fn item_creator_self_navigation_preserves_the_item_and_parent_profile() {
        let ctx = egui::Context::default();
        let mut app = crate::ClientApp::new(&ctx, crate::LaunchOptions { offline: true, ..Default::default() });
        app.open_profile(&ctx, 1);
        app.profile.identity = Some(identity());
        app.profile.wearing.items = catalog_fixture();
        app.profile.open_item(&ctx, ItemType::Asset, 607702162);
        let scroll = app.profile.scroll_id();
        crate::tests::click_text(&mut app, &ctx, "Roblox");
        assert_eq!(app.profile.user_id(), Some(1));
        assert_eq!(app.profile.tab, Tab::About);
        assert_eq!(app.profile_history.len(), 1);
        app.back_profile();
        assert_eq!(app.profile.scroll_id(), scroll);
        assert_eq!(app.profile.item.as_ref().unwrap().id, 607702162);
        app.back_profile();
        assert_eq!(app.profile.tab, Tab::About);
        assert!(app.profile_history.is_empty());
    }

    #[test]
    fn opening_loaded_worn_items_reuses_metadata_without_duplicate_requests() {
        let ctx = egui::Context::default();
        let mut profile = Profile::new(false);
        profile.header_requested = true;
        profile.wearing.items = catalog_fixture();
        profile.open_item(&ctx, ItemType::Bundle, 192);
        assert!(!profile.item_loading);
        let revision = profile.item_revision;
        profile.open_item(&ctx, ItemType::Asset, 607702162);
        assert!(!profile.item_loading);
        profile.tx.send(Event::Item(revision, Err("Old metadata error".into()))).unwrap();
        profile.poll(&ctx);
        assert_eq!(profile.item.as_ref().unwrap().id, 607702162);
        assert!(profile.item_error.is_none());
        assert_eq!(profile.item_history.len(), 1);
    }

    #[test]
    fn item_refresh_failure_retains_loaded_details_without_replacing_the_main_profile() {
        let ctx = egui::Context::default();
        let mut profile = Profile::new(true);
        profile.wearing.items = catalog_fixture();
        profile.open_item(&ctx, ItemType::Asset, 607702162);
        let scroll = profile.scroll_id();
        profile.item_loading = true;
        profile.tx.send(Event::Item(profile.item_revision, Err("Roblox returned HTTP 429.".into()))).unwrap();
        profile.poll(&ctx);
        assert!(!profile.item_loading);
        assert_eq!(profile.scroll_id(), scroll);
        assert_eq!(profile.item.as_ref().unwrap().description.as_deref(), Some("Powering Imagination!"));
        assert_eq!(profile.item_error.as_deref(), Some("Roblox returned HTTP 429."));
        assert!(profile.item_history.is_empty());
    }

    #[test]
    fn item_account_changes_discard_metadata_history_and_late_responses() {
        let ctx = egui::Context::default();
        let mut profile = Profile::new(true);
        profile.wearing.items = catalog_fixture();
        profile.open_item(&ctx, ItemType::Bundle, 192);
        profile.open_item(&ctx, ItemType::Asset, 607702162);
        let revision = profile.item_revision;
        let stale = profile.item.take().unwrap();
        profile.sync_session(Some(test_session()));
        profile.tx.send(Event::Item(revision, Ok(Box::new(stale)))).unwrap();
        profile.poll(&ctx);
        assert_eq!(profile.tab, Tab::About);
        assert!(profile.item.is_none() && profile.item_history.is_empty() && !profile.item_loading && profile.item_error.is_none());
    }

    #[test]
    fn item_prices_never_infer_free_from_missing_price_or_zero_resale() {
        let mut item = catalog_fixture().pop().unwrap();
        assert_eq!(item.price_label(), "Free");
        item.price = None;
        item.price_status = None;
        assert_eq!(item.price_label(), "Price unavailable");
        item.price_status = Some("OffSale".into());
        assert_eq!(item.price_label(), "Off Sale");
        item.price_status = Some("NoResellers".into());
        assert_eq!(item.price_label(), "No Resellers");
        item.lowest_resale_price = Some(250);
        assert_eq!(item.price_label(), "R$ 250");
    }

    #[test]
    fn wearing_sort_matches_original_sale_price_and_numeric_id_rules() {
        let item = |id, is_off_sale, price, lowest_resale_price| Item {
            id, item_type: ItemType::Asset, name: "Item".into(), is_off_sale, price, lowest_resale_price,
            description: None, creator_name: None, creator_type: None, creator_target_id: None,
            favorite_count: None, price_status: None, bundled_items: Vec::new(),
        };
        let mut items = [item(7, false, Some(0), None), item(4, true, Some(1000), None),
            item(6, false, Some(100), None), item(1, false, Some(0), Some(999)),
            item(5, false, None, None), item(3, false, Some(100), Some(1)), item(2, false, None, Some(20))];
        items.sort_by(Item::compare_worn);
        assert_eq!(items.iter().map(|item| item.id).collect::<Vec<_>>(), [3, 6, 2, 1, 5, 7, 4]);
        let bundle = Item { item_type: ItemType::Bundle, ..item(1, false, Some(0), None) };
        assert_ne!(bundle.image_key(), items[3].image_key());
    }

    fn live_catalog_item(kind: ItemType, id: u64) {
        let ctx = egui::Context::default();
        let mut profile = Profile::new(false);
        profile.header_requested = true;
        profile.open_item(&ctx, kind, id);
        let started = std::time::Instant::now();
        while profile.item_loading && started.elapsed() < std::time::Duration::from_secs(40) {
            std::thread::sleep(std::time::Duration::from_millis(20));
            profile.poll(&ctx);
        }
        assert!(!profile.item_loading, "Catalog item request timed out");
        assert!(profile.item_error.is_none(), "{kind:?}/{id}: {:?}", profile.item_error);
        let item = profile.item.as_ref().unwrap();
        assert_eq!((item.item_type, item.id), (kind, id));
        assert!(item.description.as_ref().is_some_and(|description| !description.is_empty()));
        assert_eq!(item.creator_type.as_deref(), Some("User"));
        assert_eq!(item.creator_target_id, Some(1));
        assert!(item.favorite_count.is_some());
        let image_key = item.image_key();
        profile.request_item_images(&ctx, vec![image_key]);
        let started = std::time::Instant::now();
        while profile.item_images_loading > 0 && started.elapsed() < std::time::Duration::from_secs(65) {
            std::thread::sleep(std::time::Duration::from_millis(20));
            profile.poll(&ctx);
        }
        assert_eq!(profile.item_images_loading, 0);
        assert!(profile.item_images_error.is_none(), "{:?}", profile.item_images_error);
        assert_eq!(profile.item_images.get(&image_key).unwrap().size(), [420, 420]);
    }

    #[test]
    #[ignore = "requires live public Roblox catalog and thumbnail services"]
    fn live_catalog_asset_drilldown_reads_metadata_and_detail_image() {
        live_catalog_item(ItemType::Asset, 607702162);
    }

    #[test]
    #[ignore = "requires live public Roblox catalog and thumbnail services"]
    fn live_catalog_bundle_drilldown_reads_metadata_and_detail_image() {
        live_catalog_item(ItemType::Bundle, 192);
    }

    #[test]
    #[ignore = "uses live public Roblox ProfilePlatform, catalog, games and CDN APIs"]
    fn live_platform_content_catalog_and_images_decode_without_login() {
        let ctx = egui::Context::default();
        let mut profile = Profile::new(true);
        profile.open(&ctx, 1);
        profile.offline = false;
        profile.load_header(&ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while profile.header_loading || profile.body_loading {
            assert!(std::time::Instant::now() < deadline, "Profile requests did not settle");
            profile.poll(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(profile.header_error.is_none(), "{:?}", profile.header_error);
        assert!(profile.body_error.is_none(), "{:?}", profile.body_error);
        assert!(profile.header.is_some());
        let counts = profile.header.as_ref().unwrap().counts.followers_count;
        let wearing = profile.sections.currently_wearing.as_ref().unwrap().assets.len();
        let ordering = profile.component_ordering.clone();
        profile.body_error = Some("Supplementary request failed".into());
        profile.retry_details(&ctx);
        assert!(profile.body_loading && profile.body_error.is_none());
        assert!(!profile.header_loading && profile.header_requested);
        assert_eq!(profile.header.as_ref().unwrap().counts.followers_count, counts);
        assert_eq!(profile.sections.currently_wearing.as_ref().unwrap().assets.len(), wearing);
        assert_eq!(profile.component_ordering, ordering);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while profile.body_loading {
            assert!(std::time::Instant::now() < deadline, "Profile details retry did not settle");
            profile.poll(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(profile.body_error.is_none(), "{:?}", profile.body_error);
        assert_eq!(profile.header.as_ref().unwrap().counts.followers_count, counts);
        assert_eq!(profile.sections.currently_wearing.as_ref().unwrap().assets.len(), wearing);
        assert_eq!(profile.component_ordering, ordering);
        let platform = Platform { component_ordering: profile.component_ordering, components: profile.sections };
        assert!(platform.component_ordering.contains(&Component::CurrentlyWearing));
        assert!(platform.component_ordering.contains(&Component::Experiences));
        let mut references = platform.components.currently_wearing.unwrap().assets;
        assert!(!references.is_empty());
        let actions = platform.components.actions.unwrap();
        assert!(platform.component_ordering.contains(&Component::Actions));
        assert!(actions.buttons.iter().any(|button| button.action == ProfileAction::AddFriend));
        references.push(ItemRef { asset_id: 311, item_type: ItemType::Bundle });
        let items = wearing_items(None, &references).unwrap();
        assert!(!items.is_empty());
        assert!(items.iter().all(|item| references.iter().any(|reference| reference.asset_id == item.id && reference.item_type == item.item_type)));
        assert!(items.windows(2).all(|pair| Item::compare_worn(&pair[0], &pair[1]).is_le()));
        let ids: Vec<_> = platform.components.experiences.unwrap().experiences.iter().rev().map(|game| game.universe_id).collect();
        let games = catalog::experiences(&ids, None).unwrap();
        assert!(!games.is_empty());
        assert_eq!(games.iter().map(|game| game.universe_id).collect::<Vec<_>>(), ids);
        let bundle = items.iter().find(|item| item.id == 311 && item.item_type == ItemType::Bundle).unwrap();
        assert!(!bundle.name.is_empty());
        let keys = [crate::avatar_api::ImageKey::Asset(607702162), bundle.image_key()];
        let images = crate::avatar_api::thumbnails(&keys).unwrap();
        assert_eq!(images.len(), 2);
        assert!(keys.iter().all(|key| images.iter().any(|(image_key, image)| image_key == key && image.size[0] > 0 && image.size[1] > 0)));
    }

    #[test]
    #[ignore = "uses live public Roblox APIs"]
    fn live_platform_header_decodes_without_login() {
        let header = platform(None, 1, true).unwrap().components.header.unwrap();
        assert_eq!(header.names.username, "Roblox");
        assert_eq!(header.names.primary_name, "Roblox");
        assert!(header.is_verified);
        assert!(header.counts.followers_count > 0);
    }

    #[test]
    #[ignore = "uses live public Roblox APIs"]
    fn live_identity_and_public_creations_decode_without_login() {
        let identity: Identity = public_json("https://users.roblox.com/v1/users/1").unwrap();
        assert_eq!(identity.id, 1);
        assert_eq!(identity.name, "Roblox");
        let page: CreationPage = public_json("https://games.roblox.com/v2/users/1/games?accessFilter=Public&sortOrder=Desc&limit=10").unwrap();
        assert!(!page.data.is_empty());
        assert!(page.data.iter().any(|game| game.root_place.is_some()));
    }
}
