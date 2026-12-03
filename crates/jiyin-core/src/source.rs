//! What a source has to do, mirroring MyGo Music's `music.Source`.
//!
//! Every method but [`Source::info`] and [`Source::can`] has a default that
//! reports it unsupported, which is how a plugin written for MyGo can leave
//! out the functions it doesn't have: the app asks `can` before asking for
//! anything.

use crate::error::SourceError;
use crate::model::*;
use std::collections::HashMap;

pub type SourceResult<T> = Result<T, SourceError>;

/// A source that has something to show while the listener signs in, such as a
/// QR code.
pub trait Prompter {
    fn on_sign_in_prompt(&self, show: Box<dyn Fn(SignInPrompt) + Send + Sync>);
}

/// A source that wants to know what's played, for its Recent. One that keeps
/// that itself, as a service does, needn't be.
pub trait Recorder {
    fn played(&self, track: Track);
}

/// Where the app gets music. Sources are used from worker threads, so they
/// have to be shareable.
pub trait Source: Send + Sync {
    fn info(&self) -> Info;

    /// Whether the source does what's named, by the name of its plugin's
    /// function, such as `lyrics` or `like`. It answers at once, without
    /// starting anything.
    fn can(&self, what: &str) -> bool;

    fn setting(&self, _key: &str) -> String {
        String::new()
    }

    fn set_setting(&self, _key: &str, _value: &str) -> SourceResult<()> {
        Err(SourceError::unsupported("settings"))
    }

    /// Asks the listener, through the desktop, for more of what the source
    /// plays, and takes it in. Answers whether there is more on its way.
    fn add_music(self: std::sync::Arc<Self>) -> SourceResult<bool> {
        let _ = self;
        Ok(false)
    }

    /// Whether the source is busy taking in what it was given.
    fn scanning(&self) -> bool {
        false
    }

    fn sign_in(&self) -> SourceResult<Account> {
        Err(SourceError::unsupported("sign in"))
    }

    fn sign_out(&self) -> SourceResult<()> {
        Err(SourceError::unsupported("sign out"))
    }

    fn account(&self) -> SourceResult<Option<Account>> {
        Ok(None)
    }

    fn search(&self, _query: &str, _kind: SearchKind, _offset: i64) -> SourceResult<SearchResult> {
        Err(SourceError::unsupported("search"))
    }

    /// What a search being typed may be after.
    fn suggest(&self, _query: &str) -> SourceResult<Vec<String>> {
        Err(SourceError::unsupported("suggest"))
    }

    fn playlists(&self) -> SourceResult<Vec<Playlist>> {
        Err(SourceError::unsupported("playlists"))
    }

    fn playlist(&self, _id: &str) -> SourceResult<Playlist> {
        Err(SourceError::unsupported("playlist"))
    }

    fn album(&self, _id: &str) -> SourceResult<AlbumPage> {
        Err(SourceError::unsupported("album"))
    }

    fn artist(&self, _id: &str) -> SourceResult<ArtistPage> {
        Err(SourceError::unsupported("artist"))
    }

    fn liked(&self, _offset: i64) -> SourceResult<Page> {
        Err(SourceError::unsupported("liked"))
    }

    fn recent(&self) -> SourceResult<Vec<Track>> {
        Err(SourceError::unsupported("recent"))
    }

    fn home(&self) -> SourceResult<Browse> {
        Err(SourceError::unsupported("home"))
    }

    fn browse(&self, _page: &str) -> SourceResult<Browse> {
        Err(SourceError::unsupported("browse"))
    }

    fn is_liked(&self, _ids: &[String]) -> SourceResult<HashMap<String, bool>> {
        Err(SourceError::unsupported("isLiked"))
    }

    fn like(&self, _id: &str, _on: bool) -> SourceResult<()> {
        Err(SourceError::unsupported("like"))
    }

    fn like_episode(&self, _id: &str, _on: bool) -> SourceResult<()> {
        Err(SourceError::unsupported("likeEpisode"))
    }

    fn create_playlist(&self, _name: &str) -> SourceResult<Playlist> {
        Err(SourceError::unsupported("createPlaylist"))
    }

    fn rename_playlist(&self, _id: &str, _name: &str) -> SourceResult<()> {
        Err(SourceError::unsupported("renamePlaylist"))
    }

    fn delete_playlist(&self, _id: &str) -> SourceResult<()> {
        Err(SourceError::unsupported("deletePlaylist"))
    }

    fn add_to_playlist(&self, _id: &str, _track_ids: &[String]) -> SourceResult<()> {
        Err(SourceError::unsupported("addToPlaylist"))
    }

    fn remove_from_playlist(&self, _id: &str, _track_ids: &[String]) -> SourceResult<()> {
        Err(SourceError::unsupported("removeFromPlaylist"))
    }

    fn move_playlist_track(&self, _id: &str, _from: i64, _to: i64) -> SourceResult<()> {
        Err(SourceError::unsupported("movePlaylistTrack"))
    }

    fn save_playlist(&self, _id: &str, _on: bool) -> SourceResult<()> {
        Err(SourceError::unsupported("savePlaylist"))
    }

    fn follow_artist(&self, _id: &str, _on: bool) -> SourceResult<()> {
        Err(SourceError::unsupported("followArtist"))
    }

    fn save_album(&self, _id: &str, _on: bool) -> SourceResult<()> {
        Err(SourceError::unsupported("saveAlbum"))
    }

    fn saved_albums(&self, _offset: i64) -> SourceResult<AlbumList> {
        Err(SourceError::unsupported("savedAlbums"))
    }

    fn shows(&self) -> SourceResult<Vec<Show>> {
        Err(SourceError::unsupported("shows"))
    }

    fn show(&self, _id: &str, _offset: i64) -> SourceResult<ShowPage> {
        Err(SourceError::unsupported("show"))
    }

    fn subscribe_show(&self, _id: &str, _on: bool) -> SourceResult<()> {
        Err(SourceError::unsupported("subscribeShow"))
    }

    fn stations(&self) -> SourceResult<Vec<Station>> {
        Err(SourceError::unsupported("stations"))
    }

    fn station_next(&self, _id: &str) -> SourceResult<Vec<Track>> {
        Err(SourceError::unsupported("stationNext"))
    }

    fn comments(&self, _track_id: &str, _offset: i64) -> SourceResult<CommentPage> {
        Err(SourceError::unsupported("comments"))
    }

    fn like_comment(&self, _track_id: &str, _comment_id: &str, _on: bool) -> SourceResult<()> {
        Err(SourceError::unsupported("likeComment"))
    }

    fn post_comment(&self, _track_id: &str, _text: &str) -> SourceResult<Comment> {
        Err(SourceError::unsupported("postComment"))
    }

    fn lyrics(&self, _id: &str) -> SourceResult<Lyrics> {
        Err(SourceError::unsupported("lyrics"))
    }

    fn stream(&self, _id: &str, _quality: &str) -> SourceResult<Stream> {
        Err(SourceError::unsupported("stream"))
    }

    fn remote_play(&self, _ids: &[String], _start: i64, _position: i64) -> SourceResult<()> {
        Err(SourceError::unsupported("remotePlay"))
    }

    fn remote_pause(&self) -> SourceResult<()> {
        Err(SourceError::unsupported("remotePause"))
    }

    fn remote_resume(&self) -> SourceResult<()> {
        Err(SourceError::unsupported("remoteResume"))
    }

    fn remote_seek(&self, _position: i64) -> SourceResult<()> {
        Err(SourceError::unsupported("remoteSeek"))
    }

    fn remote_volume(&self, _percent: i64) -> SourceResult<()> {
        Err(SourceError::unsupported("remoteVolume"))
    }

    fn remote_state(&self) -> SourceResult<RemoteState> {
        Err(SourceError::unsupported("remoteState"))
    }

    fn remote_devices(&self) -> SourceResult<Vec<Device>> {
        Err(SourceError::unsupported("remoteDevices"))
    }

    fn remote_use(&self, _device_id: &str) -> SourceResult<()> {
        Err(SourceError::unsupported("remoteUse"))
    }

    /// Told what the listener played, for a source that keeps a Recent of its
    /// own. One that keeps that in a service needn't.
    fn played(&self, _track: Track) {}
}
