//! What the app says, in the language the listener chose. The English is the
//! key, so a string this file does not know stays as it was written.

use crate::settings::Language;

/// `key` in `language`, or in English where there is no Chinese for it.
pub fn tr(language: Language, key: &'static str) -> &'static str {
    if language != Language::Chinese {
        return key;
    }
    match key {
        "Settings" => "设置",
        "General" => "通用",
        "Sources" => "来源",
        "Search" => "搜索",
        "Home" => "首页",
        "Liked Songs" => "喜欢的音乐",
        "Search Results" => "搜索结果",
        "Album" => "专辑",
        "Artist" => "艺人",
        "Playlist" => "歌单",
        "Songs" => "歌曲",
        "Albums" => "专辑",
        "Artists" => "艺人",
        "Playlists" => "歌单",
        "Podcasts" => "播客",
        "Play" => "播放",
        "Shuffle" => "随机播放",
        "See All" => "查看全部",
        "Nothing found" => "没有找到",
        "Nothing here yet." => "这里还什么都没有",
        "Loading…" => "加载中…",
        "Add music folders" => "添加音乐文件夹",
        "Looking for music…" => "正在查找音乐…",
        "Nothing playing" => "未在播放",
        "Lyrics" => "歌词",
        "Up Next" => "播放队列",
        "Stage" => "舞台",
        "Wall" => "歌词墙",
        "Nothing queued yet." => "队列还是空的",
        "No lyrics" => "没有歌词",
        "No lyrics. Enjoy the music." => "没有歌词，享受音乐吧。",
        "Buffering…" => "缓冲中…",
        "Lyrics will show here." => "歌词会显示在这里。",
        "Songs you like will show here" => "你喜欢的歌曲会出现在这里",
        "No songs" => "暂无歌曲",
        "No albums" => "暂无专辑",
        "Appearance" => "外观",
        "Light, dark, or whatever the system is set to." => "浅色、深色，或跟随系统。",
        "System" => "跟随系统",
        "Light" => "浅色",
        "Dark" => "深色",
        "Language" => "语言",
        "The language the app speaks." => "应用界面使用的语言。",
        "On" => "开",
        "Off" => "关",
        _ => key,
    }
}

/// How many songs, as the language counts them.
pub fn song_count(language: Language, count: usize) -> String {
    if language == Language::Chinese {
        return format!("{count} 首歌曲");
    }
    if count == 1 {
        "1 song".to_string()
    } else {
        format!("{count} songs")
    }
}

/// How many albums, as the language counts them.
pub fn album_count(language: Language, count: usize) -> String {
    if language == Language::Chinese {
        return format!("{count} 张专辑");
    }
    if count == 1 {
        "1 album".to_string()
    } else {
        format!("{count} albums")
    }
}

/// A source's own title or count, in the language the app speaks: the local
/// source writes them in English, and so may a plugin.
pub fn source_text(language: Language, text: &str) -> String {
    if language != Language::Chinese {
        return text.to_string();
    }
    if let Some(title) = match text {
        "Recently Played" => Some("最近播放"),
        "Songs" => Some("歌曲"),
        "Albums" => Some("专辑"),
        "Artists" => Some("艺人"),
        "Playlists" => Some("歌单"),
        "Podcasts" => Some("播客"),
        "Liked Songs" => Some("喜欢的音乐"),
        _ => None,
    } {
        return title.to_string();
    }
    for (suffix, unit) in [
        (" songs", " 首歌曲"),
        (" tracks", " 首歌曲"),
        (" albums", " 张专辑"),
        (" artists", " 位艺人"),
        (" playlists", " 个歌单"),
    ] {
        if let Some(count) = text
            .strip_suffix(suffix)
            .filter(|count| count.chars().all(|c| c.is_ascii_digit()))
        {
            return format!("{count}{unit}");
        }
    }
    text.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chinese_is_chinese_and_the_rest_is_as_written() {
        assert_eq!(tr(Language::Chinese, "Settings"), "设置");
        assert_eq!(tr(Language::English, "Settings"), "Settings");
        // A string with no Chinese stays as it was written.
        assert_eq!(tr(Language::Chinese, "Born to Run"), "Born to Run");
        assert_eq!(song_count(Language::Chinese, 3), "3 首歌曲");
        assert_eq!(song_count(Language::English, 1), "1 song");
        assert_eq!(album_count(Language::English, 2), "2 albums");
    }
}
