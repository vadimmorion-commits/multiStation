use crate::access;
use crate::backup;
use crate::crypto;
use crate::db::{state_vector, Node};
use crate::error::{AppError, AppResult};
use crate::events::{create_local_event, event_from_row, EVENT_COLUMNS};
use crate::files;
use crate::security;
use crate::sync::{
    self, create_invite, create_network, encode_invite, missing_events_for_pull, sync_all,
    sync_peer, verify_peer_request, InvitePayload, PeerInfo, PullRequest, PushRequest,
};
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query as QueryExtractor, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::IpAddr;
use std::sync::Arc;

const DEFAULT_EVENT_LIMIT: i64 = 100;

pub fn local_router(node: Arc<Node>) -> Router {
    let cors = tower_http::cors::CorsLayer::new()
        .allow_origin(tower_http::cors::Any)
        .allow_methods([
            axum::http::Method::GET,
            axum::http::Method::POST,
            axum::http::Method::OPTIONS,
        ])
        .allow_headers(tower_http::cors::Any);
    Router::new()
        .route("/", get(index))
        .route("/favicon.svg", get(favicon))
        .route("/api/status", get(status))
        .route("/api/network", get(network_info))
        .route("/api/network/create", post(network_create))
        .route("/api/network/invite", post(network_invite))
        .route("/api/network/join", post(network_join))
        .route("/api/network/lan-info", get(network_lan_info))
        .route(
            "/api/network/firewall/helper",
            post(network_firewall_helper),
        )
        .route(
            "/api/network/firewall/elevated",
            get(network_firewall_elevated_info).post(network_firewall_elevated),
        )
        .route("/api/network/diagnose", get(crate::netdiag::diagnose_route))
        .route(
            "/api/network/topology",
            get(crate::topology::topology_route),
        )
        .route("/api/sync/run", post(sync_run))
        .route("/api/sync/nudge", post(sync_nudge))
        .route(
            "/api/sync/settings",
            get(sync::sync_settings_get)
                .post(sync::sync_settings_put)
                .put(sync::sync_settings_put),
        )
        .route(
            "/api/autostart",
            get(crate::autostart::get)
                .post(crate::autostart::set)
                .put(crate::autostart::set),
        )
        .route("/api/devices", get(devices))
        .route("/api/devices/{id}/approve", post(device_approve))
        .route("/api/devices/{id}/reject", post(device_reject))
        .route("/api/devices/{id}/revoke", post(device_revoke))
        .route("/api/devices/{id}/address", post(device_set_address))
        .route("/api/aliases", get(aliases_list).post(alias_set))
        .route("/api/grants", get(grants_list).post(grant_create_route))
        .route("/api/grants/{id}/revoke", post(grant_revoke_route))
        .route("/api/calls/signal", post(call_signal))
        .route("/api/calls/signals", get(call_signals))
        .route("/api/admin/overview", get(crate::admin::overview))
        .route("/api/admin/users", get(crate::admin::users))
        .route(
            "/api/admin/groups",
            get(crate::admin::groups).post(crate::admin::create_group),
        )
        .route("/api/admin/ads/global", post(crate::admin::ads_global))
        .route("/api/admin/ads/exempt", post(crate::admin::ads_exempt))
        .route(
            "/api/admin/feedback",
            get(crate::admin::feedback_list).post(crate::admin::feedback_update),
        )
        .route("/api/feedback", post(crate::admin::feedback_create))
        .route("/api/admin/analytics", get(crate::admin::analytics_summary))
        .route(
            "/api/analytics/events",
            post(crate::admin::analytics_ingest),
        )
        .route(
            "/api/analytics/region",
            get(crate::admin::region_get).post(crate::admin::region_set),
        )
        .route(
            "/api/analytics/telemetry",
            get(analytics_telemetry_get).post(analytics_telemetry_set),
        )
        .route(
            "/api/analytics/telemetry/notice",
            post(analytics_telemetry_notice),
        )
        .route(
            "/api/analytics/telemetry/endpoint",
            post(analytics_telemetry_endpoint),
        )
        .route(
            "/api/analytics/telemetry/send",
            post(analytics_telemetry_send),
        )
        .route("/api/analytics/monthly", post(analytics_monthly_ingest))
        .route("/api/ads/events", post(crate::admin::ad_event))
        .route("/api/admin/audit", get(crate::admin::audit_list))
        .route(
            "/api/admin/settings",
            get(crate::admin::settings_get).post(crate::admin::settings_set),
        )
        .route("/api/plugins", get(crate::plugins::plugins_list))
        .route(
            "/api/plugins/install",
            post(crate::plugins::plugins_install),
        )
        .route("/api/plugins/resolve", get(crate::plugins::plugins_resolve))
        .route("/api/plugins/{id}", delete(crate::plugins::plugins_remove))
        .route(
            "/api/plugins/{id}/toggle",
            post(crate::plugins::plugins_toggle),
        )
        .route(
            "/api/integrations",
            get(crate::integrations::integrations_get).post(crate::integrations::integrations_set),
        )
        .route(
            "/api/entitlements",
            get(crate::integrations::entitlements_get).post(crate::integrations::entitlements_post),
        )
        .route("/api/transport/plan", get(crate::transport_api::plan_route))
        .route(
            "/api/transport/probe",
            get(crate::transport_api::probe_route),
        )
        .route(
            "/api/photos/folders",
            get(crate::photos::get_folders).post(crate::photos::set_folders),
        )
        .route("/api/photos/scan-suggest", get(crate::photos::scan_suggest))
        .route("/api/photos/frame", get(crate::photos::frame_list))
        .route("/api/photos/raw", get(crate::photos::raw))
        .route("/api/update/check", get(crate::update::check_update))
        .route("/api/update/apply", post(crate::update::apply_update))
        .route(
            "/api/update/installer",
            get(crate::install_mode::installer_status),
        )
        .route("/api/update/stage", post(crate::update::stage_file))
        .route(
            "/api/update/verify-staged",
            post(crate::update::verify_staged),
        )
        .route(
            "/api/update/install-staged",
            post(crate::update::install_staged),
        )
        .route(
            "/api/update/staged",
            axum::routing::delete(crate::update::clear_staged),
        )
        .route("/api/update/status", get(crate::status::status_get))
        .route(
            "/api/update/status/refresh",
            post(crate::status::status_refresh),
        )
        .route(
            "/api/update/mirrors",
            get(crate::mirrors::mirrors_get).put(crate::mirrors::mirrors_put),
        )
        .route(
            "/api/update/mirrors/check",
            post(crate::mirrors::mirrors_check),
        )
        .route(
            "/api/update/mirrors/fetch",
            post(crate::mirrors::mirrors_fetch),
        )
        .route(
            "/api/update/peers/check",
            post(crate::update_share::peers_check),
        )
        .route(
            "/api/update/peers/fetch",
            post(crate::update_share::peers_fetch),
        )
        .route(
            "/api/update/carry",
            get(crate::carry::status).delete(crate::carry::remove),
        )
        .route("/api/update/carry/fetch", post(crate::carry::fetch))
        .route(
            "/api/update/share-settings",
            get(crate::update_share::share_settings_get)
                .put(crate::update_share::share_settings_put),
        )
        .route(
            "/api/transport/settings",
            get(crate::transport_api::transport_settings)
                .post(crate::transport_api::set_transport_settings),
        )
        .route(
            "/api/proxy",
            get(crate::extras::proxy_get).post(crate::extras::proxy_set),
        )
        .route("/api/bundle/export", get(crate::extras::bundle_export))
        .route("/api/bundle/import", post(crate::extras::bundle_import))
        .route("/api/chats/search", get(crate::extras::chat_search))
        .route(
            "/api/media/{id}/position",
            get(crate::extras::media_position_get).post(crate::extras::media_position_set),
        )
        .route(
            "/api/media/favorites",
            get(crate::organizer::favorites::list).put(crate::organizer::favorites::replace),
        )
        .route(
            "/api/media/favorites/{id}",
            post(crate::organizer::favorites::add).delete(crate::organizer::favorites::remove),
        )
        .route(
            "/api/organizer/profiles",
            get(crate::organizer::api::profiles_list).post(crate::organizer::api::profile_create),
        )
        .route(
            "/api/organizer/profiles/{id}",
            get(crate::organizer::api::profile_get)
                .put(crate::organizer::api::profile_update)
                .delete(crate::organizer::api::profile_delete),
        )
        .route(
            "/api/organizer/preview",
            post(crate::organizer::api::preview),
        )
        .route(
            "/api/organizer/preview/cancel",
            post(crate::organizer::api::preview_cancel),
        )
        .route(
            "/api/organizer/batches/{id}",
            get(crate::organizer::api::batch_get).delete(crate::organizer::api::batch_discard),
        )
        .route(
            "/api/organizer/batches/{id}/ops",
            get(crate::organizer::api::batch_ops),
        )
        .route(
            "/api/organizer/batches/{id}/apply",
            post(crate::organizer::api::batch_apply),
        )
        .route(
            "/api/organizer/batches/{id}/resume",
            post(crate::organizer::api::batch_apply),
        )
        .route(
            "/api/organizer/batches/{id}/pause",
            post(crate::organizer::api::batch_pause),
        )
        .route(
            "/api/organizer/batches/{id}/cancel",
            post(crate::organizer::api::batch_cancel),
        )
        .route(
            "/api/organizer/batches/{id}/rollback",
            post(crate::organizer::api::batch_rollback),
        )
        .route(
            "/api/organizer/journal",
            get(crate::organizer::api::journal),
        )
        .route(
            "/api/organizer/quarantine",
            get(crate::organizer::api::quarantine_list),
        )
        .route(
            "/api/organizer/quarantine/purge",
            post(crate::organizer::api::quarantine_purge),
        )
        .route(
            "/api/organizer/quarantine/{id}/restore",
            post(crate::organizer::api::quarantine_restore),
        )
        .route(
            "/api/organizer/templates/examples",
            get(crate::organizer::api::template_examples),
        )
        .route(
            "/api/playlists",
            get(crate::extras::playlists_list).post(crate::extras::playlist_create),
        )
        .route("/api/playlists/{id}", get(crate::extras::playlist_get))
        .route(
            "/api/playlists/{id}/items",
            post(crate::extras::playlist_add_item),
        )
        .route(
            "/api/playlists/{pid}/items/{mid}",
            delete(crate::extras::playlist_remove_item),
        )
        .route(
            "/api/calendar",
            get(crate::extras::calendar_list).post(crate::extras::calendar_create),
        )
        .route(
            "/api/calendar/{id}",
            axum::routing::patch(crate::extras::calendar_update)
                .delete(crate::extras::calendar_delete),
        )
        .route(
            "/api/projects",
            get(crate::extras::projects_list).post(crate::extras::project_create),
        )
        .route(
            "/api/projects/{id}/docs",
            get(crate::extras::project_docs_list).post(crate::extras::project_doc_create),
        )
        .route(
            "/api/backups/schedule",
            get(crate::extras::backup_schedule_get).post(crate::extras::backup_schedule_set),
        )
        .route("/api/discovery", get(discovery_list))
        .route("/api/platform", get(platform_info))
        .route("/api/release/status", get(release_status))
        .route("/api/app/quit", post(crate::desktop::quit))
        .route(
            "/api/app/window-closed",
            post(crate::desktop::window_closed),
        )
        .route(
            "/api/app/open-section",
            get(app_open_section_take).post(app_open_section_set),
        )
        .route("/api/app/tray", get(crate::desktop::tray_info))
        .route(
            "/api/app/desktop-shortcuts",
            post(crate::desktop::desktop_shortcuts),
        )
        .route(
            "/api/app/minimize-to-tray",
            post(crate::desktop::minimize_to_tray),
        )
        .route("/api/app/shutdown", post(crate::desktop::shutdown))
        .route(
            "/api/app/install",
            get(crate::install_mode::install_info).post(crate::install_mode::install_app),
        )
        .route(
            "/api/app/install/notice-seen",
            post(crate::install_mode::notice_seen),
        )
        .route(
            "/api/app/background",
            get(crate::desktop::background_get).put(crate::desktop::background_put),
        )
        .route(
            "/api/app/keep-running",
            get(crate::desktop::background_get)
                .post(crate::desktop::background_put)
                .put(crate::desktop::background_put),
        )
        .route("/api/media/local/{id}/reveal", post(local_media_reveal))
        .route("/api/media/local/trash", post(crate::media_actions::trash))
        .route(
            "/api/media/local/{id}/import",
            post(crate::media_actions::import_file),
        )
        .route(
            "/api/photos/trash",
            post(crate::media_actions::trash_photos),
        )
        .route(
            "/api/photos/import",
            post(crate::media_actions::import_photo),
        )
        .route(
            "/api/photos/documents",
            post(crate::media_actions::photos_documents),
        )
        .route("/api/parent", get(parent_status))
        .route("/api/parent/password", post(parent_password))
        .route("/api/parent/unlock", post(parent_unlock))
        .route("/api/parent/lock", post(parent_lock))
        .route(
            "/api/roles/policy",
            get(roles_policy_get).put(roles_policy_put),
        )
        .route(
            "/api/roles/blocks",
            get(roles_blocks_list).post(roles_block_add),
        )
        .route("/api/media", get(media_list).post(media_add))
        .route("/api/desktop-tidy", get(crate::desktop_tidy::scan))
        .route(
            "/api/desktop-tidy/preview",
            post(crate::desktop_tidy::preview),
        )
        .route(
            "/api/desktop-tidy/apply",
            post(crate::desktop_tidy::apply_plan),
        )
        .route(
            "/api/desktop-tidy/undo",
            post(crate::desktop_tidy::undo_batch),
        )
        .route("/api/docs", get(crate::doc_scan::list))
        .route("/api/docs/scan", post(crate::doc_scan::scan))
        .route("/api/docs/scan/status", get(crate::doc_scan::status))
        .route("/api/docs/{id}/kind", post(crate::doc_scan::set_kind))
        .route("/api/docs/{id}/content", get(crate::doc_scan::content))
        .route("/api/docs/{id}/path", get(crate::doc_scan::path_of))
        .route("/api/docs/{id}/open", post(crate::doc_scan::open))
        .route("/api/docs/{id}/reveal", post(crate::doc_scan::reveal))
        .route("/api/audio/info", get(crate::audio::api::info))
        .route("/api/audio/status", get(crate::audio::api::status))
        .route("/api/audio/play", post(crate::audio::api::play))
        .route("/api/audio/stop", post(crate::audio::api::stop))
        .route("/api/audio/volume", post(crate::audio::api::volume))
        .route("/api/media/local", get(local_media_list))
        .route("/api/media/local/scan", post(local_media_scan))
        .route("/api/media/local/scan/status", get(local_media_scan_status))
        .route(
            "/api/media/local/scan/cancel",
            post(local_media_scan_cancel),
        )
        .route("/api/media/local/cleanup", post(local_media_cleanup))
        .route(
            "/api/media/excluded",
            get(crate::media_exclude::excluded_list).post(crate::media_exclude::excluded_add),
        )
        .route(
            "/api/media/excluded/restore",
            post(crate::media_exclude::excluded_restore),
        )
        .route("/api/media/local/{id}", delete(local_media_delete))
        .route("/api/media/local/{id}/stream", get(local_media_stream))
        .route("/api/media/local/{id}/cover", get(local_media_cover))
        .route("/api/media/local/{id}/download", get(local_media_download))
        .route("/api/media/{id}", delete(media_delete))
        .route("/api/notes", get(notes_list).post(notes_create))
        .route(
            "/api/notes/{id}",
            axum::routing::patch(note_update).delete(note_delete),
        )
        .route("/api/note-conflicts", get(note_conflicts))
        .route("/api/tasks", get(tasks_list).post(task_create))
        .route(
            "/api/tasks/{id}",
            axum::routing::patch(task_update).delete(task_delete),
        )
        .route("/api/library", get(library_list).post(library_create))
        .route(
            "/api/library/{id}",
            axum::routing::patch(library_update).delete(library_delete),
        )
        .route(
            "/api/chats",
            get(crate::chat::chats_list).post(crate::chat::chat_create),
        )
        .route("/api/chats/{id}", delete(crate::chat::chat_delete))
        .route("/api/chats/trash", get(crate::chat::chat_trash_list))
        .route("/api/family/ownership", get(family_ownership))
        .route("/api/family/backup", post(family_backup))
        .route("/api/family/transfer", post(family_transfer))
        .route("/api/family/recovery-code", post(family_recovery_code))
        .route("/api/family/takeover", post(family_takeover))
        .route("/api/family/report", post(family_report))
        .route("/api/family/vote", post(family_vote))
        .route("/api/family/passport", get(family_passport))
        .route("/api/family/confirm-adult", post(family_confirm_adult))
        .route("/api/family/passport/export", post(family_passport_export))
        .route(
            "/api/family/passport/restore",
            post(family_passport_restore).layer(DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .route("/api/chats/{id}/restore", post(crate::chat::chat_restore))
        .route(
            "/api/chats/{id}/messages",
            get(crate::chat::chat_messages).post(crate::chat::chat_message_create),
        )
        .route("/api/chats/{id}/read", post(crate::chat::chat_mark_read))
        .route("/api/chats/{id}/clear", post(crate::chat::chat_clear))
        .route(
            "/api/chats/{id}/pin",
            axum::routing::put(crate::chat::chat_pin),
        )
        .route(
            "/api/chats/{id}/mute",
            axum::routing::put(crate::chat::chat_mute),
        )
        .route(
            "/api/messages/{id}",
            axum::routing::patch(crate::chat::message_edit_handler)
                .delete(crate::chat::message_delete_handler),
        )
        .route(
            "/api/messages/{id}/reactions",
            post(crate::chat::message_reaction_add),
        )
        .route(
            "/api/messages/{id}/reaction",
            axum::routing::put(crate::chat::message_reaction_set),
        )
        .route(
            "/api/messages/{id}/star",
            axum::routing::put(crate::chat::message_star),
        )
        .route("/api/starred", get(crate::chat::starred_list))
        .route(
            "/api/chats/{id}/attachments",
            post(chat_attachment_upload).layer(DefaultBodyLimit::max(
                crate::attachments::MAX_ATTACHMENT as usize + 1024,
            )),
        )
        .route("/api/attachments/{hash}", get(attachment_download))
        .route("/api/attachments/{hash}/fetch", post(attachment_fetch))
        .route("/api/files", get(files_list).post(file_upload))
        .route("/api/files/{id}", delete(file_delete))
        .route("/api/files/{id}/download", get(file_download))
        .route("/api/files/{id}/stream", get(file_stream))
        .route("/api/files/{id}/share", post(file_share))
        .route("/api/files/{id}/pull", post(file_pull))
        .route("/api/files/{id}/swarm", post(file_swarm_pull))
        .route("/api/files/{id}/meta", post(file_meta_set))
        .route("/api/files/{id}/policy", post(file_policy_set))
        .route(
            "/api/transfer/settings",
            get(transfer_settings_get).post(transfer_settings_set),
        )
        .route("/api/tips", get(crate::tips::get).post(crate::tips::post))
        .route("/api/notifications", get(notifications_list))
        .route(
            "/api/security/blacklist",
            get(blacklist_list).post(blacklist_add),
        )
        .route("/api/security/blacklist/{source}", delete(blacklist_remove))
        .route("/api/security/knocks", get(knocks_list).post(knock_record))
        .route(
            "/api/security/knock-limit",
            get(knock_limit_get).put(knock_limit_put),
        )
        .route("/api/security/tls", get(tls_status).post(tls_set))
        .route("/api/location", get(location_latest))
        .route(
            "/api/location/share",
            get(location_share_get).post(location_share_set),
        )
        .route("/api/location/report", post(location_report))
        .route("/api/location/history", get(location_history))
        .route("/api/location/places", get(location_places))
        .route("/api/location/find", post(location_find))
        .route(
            "/api/location/settings",
            get(location_settings_get).put(location_settings_put),
        )
        .route("/api/reach", get(reach_get).post(reach_set))
        .route("/api/tunnel", get(tunnel_get).post(tunnel_set))
        .route("/api/syshelp/status", get(syshelp_status))
        .route("/api/syshelp/catalog", get(syshelp_catalog))
        .route("/api/contacts", get(crate::contacts::list))
        .route(
            "/api/contacts/{id}/route",
            axum::routing::put(crate::contacts::route_put),
        )
        .route(
            "/api/tor",
            get(crate::tor::get_settings).post(crate::tor::set_settings),
        )
        .route("/api/tor/check", post(crate::tor::check))
        .route(
            "/api/ygg",
            get(crate::ygg::get_settings).post(crate::ygg::set_settings),
        )
        .route("/api/contacts/code", get(crate::contacts::code_get))
        .route(
            "/api/contacts/code/rotate",
            post(crate::contacts::code_rotate),
        )
        .route(
            "/api/contacts/settings",
            get(crate::contacts::settings_get).put(crate::contacts::settings_put),
        )
        .route("/api/contacts/request", post(crate::contacts::request_send))
        .route("/api/contacts/{id}/accept", post(crate::contacts::accept))
        .route("/api/contacts/{id}/promote", post(crate::contacts::promote))
        .route("/api/contacts/{id}/reject", post(crate::contacts::reject))
        .route("/api/contacts/{id}/refresh", post(crate::contacts::refresh))
        .route(
            "/api/contacts/{id}/messages",
            get(crate::contacts::messages_list).post(crate::contacts::message_send),
        )
        .route(
            "/api/contacts/{id}/messages/{message_id}/retry",
            post(crate::contacts::message_retry),
        )
        .route(
            "/api/contacts/{id}/messages/{message_id}",
            delete(crate::contacts::message_hide),
        )
        .route(
            "/api/contacts/{id}/clear",
            post(crate::contacts::messages_clear),
        )
        .route(
            "/api/contacts/{id}/shares",
            get(crate::contacts::shares_list).post(crate::contacts::share_add),
        )
        .route(
            "/api/contacts/{id}/shares/{file_id}",
            axum::routing::delete(crate::contacts::share_remove),
        )
        .route(
            "/api/contacts/{id}/shared",
            get(crate::contacts::remote_shared),
        )
        .route(
            "/api/contacts/{id}/shared/{file_id}/download",
            get(crate::contacts::remote_download),
        )
        .route("/api/applog", get(applog_list))
        .route(
            "/api/applog/settings",
            get(applog_settings_get).put(applog_settings_put),
        )
        .route("/api/syshelp/journal", get(syshelp_journal))
        .route("/api/syshelp/profile", get(syshelp_profile))
        .route("/api/syshelp/purpose", put(syshelp_purpose))
        .route("/api/syshelp/recheck", get(syshelp_recheck))
        .route(
            "/api/syshelp/settings",
            get(syshelp_settings_get).put(syshelp_settings_put),
        )
        .route("/api/syshelp/tweaks/apply", post(syshelp_tweak_apply))
        .route("/api/syshelp/tweaks/rollback", post(syshelp_tweak_rollback))
        .route(
            "/api/syshelp/tweaks/package/apply",
            post(syshelp_package_apply),
        )
        .route(
            "/api/syshelp/tweaks/session/rollback",
            post(syshelp_session_rollback),
        )
        .route("/api/syshelp/disk/scan", post(syshelp_disk_scan))
        .route("/api/syshelp/disk/snapshot", post(syshelp_disk_snapshot))
        .route("/api/syshelp/disk/changes", get(syshelp_disk_changes))
        .route("/api/syshelp/drivers", get(syshelp_drivers))
        .route("/api/syshelp/cleanup", get(syshelp_cleanup_scan))
        .route("/api/syshelp/cleanup/run", post(syshelp_cleanup_run))
        .route(
            "/api/syshelp/cleanup/progress",
            get(syshelp_cleanup_progress),
        )
        .route("/api/syshelp/health", get(syshelp_health))
        .route("/api/syshelp/startup", get(syshelp_startup))
        .route("/api/syshelp/open", post(syshelp_open))
        .route(
            "/api/app/window-open",
            get(crate::winopen::get_settings).put(crate::winopen::set_settings),
        )
        .route(
            "/api/app/window-theme",
            axum::routing::put(crate::winopen::set_theme),
        )
        .route("/api/pc/drives", get(pc_drives))
        .route("/api/pc/scan", get(pc_scan_status).post(pc_scan_start))
        .route("/api/pc/scan/cancel", post(pc_scan_cancel))
        .route("/api/pc/drivers", get(pc_drivers).post(pc_drivers_check))
        .route("/api/pc/windows-update", post(pc_windows_update))
        .route("/api/syshelp/helper/start", post(syshelp_helper_start))
        .route("/api/syshelp/helper/status", get(syshelp_helper_status))
        .route("/api/syshelp/helper/stop", post(syshelp_helper_stop))
        .route(
            "/api/notifications/rules",
            get(notifications_rules_get).put(notifications_rules_put),
        )
        .route("/api/notifications/emit", post(notifications_emit))
        .route(
            "/api/dashboard/layouts",
            get(dashboard_layouts_get).put(dashboard_layouts_put),
        )
        .route("/api/notifications/read-all", post(notifications_read_all))
        .route("/api/notifications/{id}/read", post(notification_read))
        .route("/api/search", get(search))
        .route("/api/events", get(events_list))
        .route("/api/backups", get(backups_list).post(backups_create))
        .route("/api/backups/{id}/verify", post(backup_verify))
        .route("/api/backups/{id}/restore", post(backup_restore))
        .route("/api/backups/diagnostics", get(backups_diagnostics))
        .route("/api/backups/repair", post(backups_repair))
        .route("/api/transfer/guide", post(transfer_guide))
        .route("/api/security/status", get(security_status))
        .route("/api/security/unlock", post(security_unlock))
        .route("/api/security/lock", post(security_lock))
        .route("/api/security/confirm", post(security_confirm))
        .route("/api/security/attempts", get(security_attempts))
        .route("/api/security/password", post(security_set_password))
        .route(
            "/api/security/password/disable",
            post(security_disable_password),
        )
        .route("/api/security/totp/setup", post(security_totp_setup))
        .route("/api/security/totp/enable", post(security_totp_enable))
        .route("/api/security/totp/disable", post(security_totp_disable))
        .route(
            "/api/security/recovery/regenerate",
            post(security_recovery_regenerate),
        )
        .route(
            "/api/video-sources",
            get(crate::video_sources::list).post(crate::video_sources::create),
        )
        .route(
            "/api/video-sources/import",
            post(crate::video_sources::import).layer(DefaultBodyLimit::max(
                crate::video_sources::IMPORT_BODY_LIMIT,
            )),
        )
        .route(
            "/api/video-sources/active",
            axum::routing::put(crate::video_sources::set_active),
        )
        .route("/api/video-sources/{id}/launch", post(crate::msx::launch))
        .route(
            "/api/iptv/playlists",
            get(crate::iptv::playlist_list)
                .post(crate::iptv::playlist_add)
                .layer(DefaultBodyLimit::max(crate::iptv::IMPORT_BODY_LIMIT)),
        )
        .route(
            "/api/iptv/playlists/{id}",
            delete(crate::iptv::playlist_remove),
        )
        .route(
            "/api/iptv/playlists/{id}/refresh",
            post(crate::iptv::playlist_refresh),
        )
        // Списки ТВ своим устройствам (`iptv_share.rs`).
        .route(
            "/api/iptv/share",
            get(crate::iptv_share::status).put(crate::iptv_share::set),
        )
        .route("/api/iptv/share/find", post(crate::iptv_share::find))
        .route("/api/iptv/share/load", post(crate::iptv_share::load))
        .route("/api/iptv/export", get(crate::iptv_share::export))
        .route(
            "/api/iptv/import",
            post(crate::iptv_share::import)
                .layer(DefaultBodyLimit::max(2 * crate::iptv::IMPORT_BODY_LIMIT)),
        )
        // Необязательный модуль внешнего торрент-движка (`engine.rs`), по умолчанию выключен.
        .route(
            "/api/engine",
            get(crate::engine::config_get).put(crate::engine::config_set),
        )
        .route("/api/engine/check", post(crate::engine::check))
        .route(
            "/api/engine/addon",
            get(crate::engine_addon::status)
                .post(crate::engine_addon::install)
                .put(crate::engine_addon::share)
                .delete(crate::engine_addon::remove),
        )
        .route(
            "/api/converter",
            get(crate::converter::status)
                .post(crate::converter::install)
                .delete(crate::converter::remove),
        )
        .route("/api/iptv/convert/{source}", get(crate::iptv::convert))
        .route("/api/engine/discover", post(crate::engine::discover))
        .route("/api/engine/open", post(crate::engine::open))
        .route(
            "/api/engine/session/{id}",
            get(crate::engine::session_get).delete(crate::engine::session_close),
        )
        .route(
            "/api/engine/session/{id}/address",
            get(crate::engine::address),
        )
        .route("/api/engine/stream/{id}", get(crate::engine::stream))
        .route("/api/iptv/channels", get(crate::iptv::channels))
        .route("/api/iptv/history", delete(crate::iptv::history_clear))
        .route(
            "/api/iptv/channels/{id}/history",
            delete(crate::iptv::history_forget),
        )
        .route(
            "/api/iptv/channels/{id}",
            axum::routing::put(crate::iptv::channel_mark),
        )
        .route(
            "/api/iptv/channels/{id}/address",
            get(crate::iptv::channel_address),
        )
        .route(
            "/api/iptv/channels/{id}/sources",
            get(crate::iptv::channel_sources),
        )
        .route("/api/iptv/play/{id}", post(crate::iptv::play))
        .route("/api/iptv/stream/{id}", get(crate::iptv::stream))
        .route("/api/iptv/hop/{id}", get(crate::iptv::hop))
        .route(
            "/api/iptv/dash/{id}/{folder}/{signature}/{*rest}",
            get(crate::iptv::dash),
        )
        .route(
            "/api/video-sources/{id}",
            axum::routing::put(crate::video_sources::update).delete(crate::video_sources::remove),
        )
        // Удалённое управление экраном (`remote/`).
        .merge(crate::remote::api::local_routes())
        // Демонстрация экрана (`screen_share/`): только смотреть.
        .merge(crate::screen_share::api::local_routes())
        // Проводник по локальной сети (`explorer/`).
        .merge(crate::explorer::api::local_routes())
        .fallback(web_static)
        // Детский профиль: закрытые маршруты и запрещённые папки (после проверки входа).
        .layer(axum::middleware::from_fn_with_state(
            Arc::clone(&node),
            crate::child_mode::middleware,
        ))
        .layer(cors)
        .layer(axum::middleware::from_fn(security_headers))
        .layer(axum::middleware::from_fn_with_state(
            Arc::clone(&node),
            local_auth,
        ))
        .layer(DefaultBodyLimit::max(256 * 1024 * 1024))
        .layer(axum::middleware::from_fn_with_state(
            Arc::clone(&node),
            local_dos,
        ))
        .with_state(node)
}

/// Ограничитель запросов и авто-блокировка IP; таймаут обработки 300 с (`DosGuard::request_timeout`).
async fn dos_guard_impl(
    node: &Arc<Node>,
    peer: bool,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let ip = req
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|c| c.0.ip())
        .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST))
        // Dual-stack сокет отдаёт IPv4-клиентов как `::ffff:a.b.c.d`: приводим к IPv4, чтобы совпадали записи
        // чёрного списка, счётчики ограничителя и освобождение loopback.
        .to_canonical();
    // Peer-порт слушает `[::]`/`0.0.0.0`: при глобальном IPv6 (или публичном IPv4) он виден всему интернету.
    // Пока владелец не включил «Доступ снаружи» (и узел не посредник и не объявлен по публичному адресу),
    // запросы не из своей сети отклоняются до всего остального. Настройка читается на каждый такой запрос.
    // Включённый адрес Yggdrasil открывает его сети только обращения контактов: синхронизация семьи, ключи,
    // присоединение и остальное по-прежнему требуют «Доступа снаружи».
    let ygg_contact = req
        .uri()
        .path()
        .starts_with(crate::contact_enc::CONTACT_PREFIX)
        && crate::ygg::accepts_source(node, &ip);
    if peer
        && !crate::reach::is_local_source(&ip)
        && !ygg_contact
        && !crate::reach::external_allowed(node)
    {
        let now = crate::crypto::now_unix();
        if let Some(n) = node.dos.note_external_rejected(now) {
            crate::applog::temp(
                node,
                "security",
                "Отклонены запросы из интернета: «Доступ снаружи» выключен",
                &format!(
                    "{n} с прошлой записи, последний источник {}",
                    crate::knocks::source_key(ip)
                ),
            );
        }
        return AppError::forbidden("external access is disabled on this device").into_response();
    }
    // Чёрный список «стуков» действует на входе peer API; не блокируется только loopback (свой компьютер), адреса
    // своей сети — блокируются, но автоматическая блокировка снимается сама через сутки (`knocks::AUTO_BLOCK_SECS`).
    let knock_source = (peer && !crate::knocks::is_exempt(&ip)).then(|| ip.to_string());
    if let Some(src) = &knock_source {
        if !crate::knocks::allow_request(node, src) {
            return AppError::forbidden("source is blocked").into_response();
        }
    }
    // Кадры и ввод идущего сеанса управления идут чаще общего предела: у сеанса свой ограничитель.
    // Куски файла от проверенного устройства тоже идут чаще: у проводника свой предел.
    let in_session = peer
        && (crate::remote::is_session_request(node, req.uri().path(), ip)
            || crate::screen_share::is_session_request(node, req.uri().path(), ip)
            || crate::explorer::is_trusted_request(node, req.uri().path(), ip));
    if !in_session && node.dos.allow(ip, peer).is_err() {
        let mut res = AppError::new(
            axum::http::StatusCode::TOO_MANY_REQUESTS,
            "too many requests, slow down",
        )
        .into_response();
        res.headers_mut()
            .insert("retry-after", "5".parse().expect("header"));
        return res;
    }
    // Применение и откат пакета упорядочивания могут идти дольше 300 с и продолжаются после обрыва запроса:
    // таймаут им не ставится (504 при продолжающейся работе вводил бы в заблуждение).
    let res = if !peer && is_long_local_route(req.uri().path()) {
        next.run(req).await
    } else {
        match tokio::time::timeout(node.dos.request_timeout(), next.run(req)).await {
            Ok(r) => r,
            Err(_) => {
                return AppError::new(axum::http::StatusCode::GATEWAY_TIMEOUT, "request timed out")
                    .into_response()
            }
        }
    };
    // Отказы детскому профилю на этом компьютере не считаются: страницы сами запрашивают закрытые разделы,
    // и блокировка на 5 минут заперла бы весь интерфейс, включая вход родителя.
    let child_refusal = !peer
        && res
            .extensions()
            .get::<crate::error::ChildRefusal>()
            .is_some();
    if !child_refusal
        && matches!(
            res.status(),
            axum::http::StatusCode::UNAUTHORIZED | axum::http::StatusCode::FORBIDDEN
        )
    {
        node.dos.record_auth_failure(ip, peer);
        if let Some(src) = &knock_source {
            let _ = crate::knocks::record_knock(node, src, "auth_failure");
        }
    }
    res
}

/// Локальные маршруты без таймаута обработки: применение, продолжение и откат пакета упорядочивания.
pub fn is_long_local_route(path: &str) -> bool {
    path.strip_prefix("/api/organizer/batches/")
        .and_then(|rest| rest.split_once('/'))
        .map(|(id, action)| {
            !id.is_empty() && !id.contains('/') && matches!(action, "apply" | "resume" | "rollback")
        })
        .unwrap_or(false)
}

async fn local_dos(
    State(node): State<Arc<Node>>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    dos_guard_impl(&node, false, req, next).await
}

async fn peer_dos(
    State(node): State<Arc<Node>>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    dos_guard_impl(&node, true, req, next).await
}

/// Заголовки безопасности для локального UI и peer API.
/// На Android peer API отвечает только в разрешённых пользователем сетях
/// (по умолчанию — Wi‑Fi; мобильная сеть отключается, пока не разрешена).
async fn peer_network_guard(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    #[cfg(target_os = "android")]
    if !crate::android::peer_allowed() {
        return AppError::forbidden(
            "peer api is disabled on metered networks (enable it in settings)",
        )
        .into_response();
    }
    next.run(req).await
}

async fn security_headers(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert("x-content-type-options", "nosniff".parse().expect("header"));
    h.insert("x-frame-options", "DENY".parse().expect("header"));
    h.insert("referrer-policy", "no-referrer".parse().expect("header"));
    h.insert(
        "permissions-policy",
        "camera=(), microphone=(self), geolocation=()"
            .parse()
            .expect("header"),
    );
    h.insert(
        "content-security-policy",
        "default-src 'self'; img-src 'self' data: blob:; media-src 'self' blob: https:; \
         style-src 'self' 'unsafe-inline'; script-src 'self' 'unsafe-inline'; connect-src 'self' https: http://*:*; \
         frame-ancestors 'none'; base-uri 'none'; form-action 'self'"
            .parse()
            .expect("header"),
    );
    res
}

async fn local_auth(
    State(node): State<Arc<Node>>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let path = req.uri().path().to_string();
    if !path.starts_with("/api/") {
        return next.run(req).await;
    }
    if let Some(origin) = req.headers().get("origin").and_then(|v| v.to_str().ok()) {
        let host = req
            .headers()
            .get("host")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let allowed = node
            .get_setting("admin.allowed_origin")
            .ok()
            .flatten()
            .filter(|v| !v.is_empty());
        let ok = origin == format!("http://{host}") || allowed.as_deref() == Some(origin);
        if !ok {
            return AppError::forbidden("cross-origin request rejected").into_response();
        }
    }
    let header_token = header_str(req.headers(), "x-dpp-token").or_else(|| {
        req.headers()
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(str::to_string)
    });
    if let Some(t) = header_token {
        if crypto::constant_time_eq(t.as_bytes(), node.local_token.as_bytes()) {
            return next.run(req).await;
        }
        return AppError::unauthorized("local API token required").into_response();
    }
    let Some(session) = session_cookie(req.headers()) else {
        return AppError::unauthorized("local API token required").into_response();
    };
    if crypto::constant_time_eq(session.as_bytes(), node.local_token.as_bytes()) {
        return next.run(req).await;
    }
    match security::session_unlocked(&node, &session) {
        Ok(Some(true)) => next.run(req).await,
        Ok(Some(false)) => {
            if path == "/api/security/status" || path == "/api/security/unlock" {
                next.run(req).await
            } else {
                (
                    axum::http::StatusCode::FORBIDDEN,
                    Json(json!({ "error": "session locked", "locked": true })),
                )
                    .into_response()
            }
        }
        _ => AppError::unauthorized("local API token required").into_response(),
    }
}

fn session_cookie(headers: &HeaderMap) -> Option<String> {
    headers
        .get("cookie")
        .and_then(|v| v.to_str().ok())
        .and_then(|cookies| {
            cookies
                .split(';')
                .filter_map(|c| c.trim().split_once('='))
                .find(|(k, _)| *k == "dpp_session")
                .map(|(_, v)| v.to_string())
        })
}

pub fn peer_router(node: Arc<Node>) -> Router {
    let guard = axum::middleware::from_fn_with_state(Arc::clone(&node), peer_tls_guard);
    Router::new()
        .route("/api/peer/health", get(peer_health))
        .route("/api/analytics/monthly", post(analytics_monthly_ingest))
        .route("/api/peer/join", post(peer_join))
        .route(
            "/api/peer/contact/request",
            post(crate::contacts::peer_request),
        )
        .route(
            "/api/peer/contact/rotate",
            post(crate::contacts::peer_rotate),
        )
        .route(
            "/api/peer/contact/update/offer",
            post(crate::contacts::peer_update_offer),
        )
        .route(
            "/api/peer/contact/update/file",
            post(crate::contacts::peer_update_file),
        )
        .route("/api/peer/update/status", get(crate::status::peer_status))
        .route(
            "/api/peer/contact/update/status",
            post(crate::contacts::peer_update_status),
        )
        .route(
            "/api/peer/update/offer",
            get(crate::update_share::peer_offer),
        )
        .route(
            "/api/peer/update/file/{kind}",
            get(crate::update_share::peer_file),
        )
        .route(
            "/api/peer/update/carried/offer",
            get(crate::carry::peer_offer),
        )
        .route(
            "/api/peer/update/carried/file/{part}",
            get(crate::carry::peer_file),
        )
        .route(
            "/api/peer/contact/status",
            post(crate::contacts::peer_status),
        )
        .route(
            "/api/peer/contact/decision",
            post(crate::contacts::peer_decision),
        )
        .route(
            "/api/peer/contact/message",
            post(crate::contacts::peer_message),
        )
        .route(
            "/api/peer/contact/shares",
            post(crate::contacts::peer_shares),
        )
        .route("/api/peer/contact/file", post(crate::contacts::peer_file))
        .route("/api/peer/tunnel/poll", post(crate::tunnel::peer_poll))
        .route("/api/peer/tunnel/reply", post(crate::tunnel::peer_reply))
        .route(
            "/api/peer/tunnel/contact/poll",
            post(crate::tunnel::contact_poll),
        )
        .route(
            "/api/peer/tunnel/contact/reply",
            post(crate::tunnel::contact_reply),
        )
        .route(
            "/t/{device_id}/{*rest}",
            axum::routing::any(crate::tunnel::forward),
        )
        .route("/api/peer/keys", post(peer_keys))
        .route("/api/peer/iptv/offer", post(crate::iptv_share::peer_offer))
        .route(
            "/api/peer/iptv/bundle",
            post(crate::iptv_share::peer_bundle),
        )
        .route("/api/peer/sync/pull", post(peer_pull))
        .route("/api/peer/sync/push", post(peer_push))
        .route("/api/peer/files/{id}/chunks/{idx}", get(peer_file_chunk))
        .route(
            "/api/peer/attachments/{hash}/chunks/{idx}",
            get(peer_attachment_chunk),
        )
        .merge(crate::remote::api::peer_routes())
        .merge(crate::screen_share::api::peer_routes())
        .merge(crate::explorer::host::peer_routes())
        .layer(guard)
        .layer(axum::middleware::from_fn_with_state(
            Arc::clone(&node),
            crate::contact_enc::middleware,
        ))
        .layer(axum::middleware::from_fn(security_headers))
        .layer(DefaultBodyLimit::max(16 * 1024 * 1024))
        .layer(axum::middleware::from_fn_with_state(
            Arc::clone(&node),
            peer_dos,
        ))
        .layer(axum::middleware::from_fn(peer_network_guard))
        .with_state(node)
}

include!(concat!(env!("OUT_DIR"), "/web_assets.rs"));

fn web_index() -> Response {
    match web_asset("index.html") {
        Some((body, mime)) => ([(axum::http::header::CONTENT_TYPE, mime)], body).into_response(),
        None => (
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "frontend is not built",
        )
            .into_response(),
    }
}

async fn web_static(uri: axum::http::Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/") {
        return (
            axum::http::StatusCode::NOT_FOUND,
            Json(json!({ "error": "not found" })),
        )
            .into_response();
    }
    if let Some((body, mime)) = web_asset(path) {
        return ([(axum::http::header::CONTENT_TYPE, mime)], body).into_response();
    }
    if path.contains('.') {
        return (axum::http::StatusCode::NOT_FOUND, "not found").into_response();
    }
    web_index()
}
const FAVICON_SVG: &str = include_str!("../assets/favicon.svg");

async fn index(
    State(node): State<Arc<Node>>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Response {
    if let Some(token) = params.get("t") {
        if crypto::constant_time_eq(token.as_bytes(), node.local_token.as_bytes()) {
            let session_id = match security::create_session(&node) {
                Ok(id) => id,
                Err(e) => return e.into_response(),
            };
            let cookie = format!("dpp_session={session_id}; HttpOnly; SameSite=Strict; Path=/");
            return (
                axum::http::StatusCode::SEE_OTHER,
                [
                    (axum::http::header::SET_COOKIE, cookie),
                    // Раздел значка «Фото»/«Видео» переживает переход: страница сразу покажет его.
                    (
                        axum::http::header::LOCATION,
                        match params
                            .get("open")
                            .and_then(|v| crate::desktop::clean_open_section(v))
                        {
                            Some(section) => format!("/?open={section}"),
                            None => "/".to_string(),
                        },
                    ),
                ],
            )
                .into_response();
        }
        return AppError::unauthorized("invalid access token").into_response();
    }
    web_index()
}
async fn favicon() -> impl IntoResponse {
    (
        [(axum::http::header::CONTENT_TYPE, "image/svg+xml")],
        FAVICON_SVG,
    )
}

async fn peer_health(State(node): State<Arc<Node>>) -> Json<Value> {
    let identity = node.identity();
    Json(json!({
        "ok": true,
        "service": "dpp-peer",
        "device_id": identity.device_id,
    }))
}

fn conn_lock(node: &Node) -> std::sync::MutexGuard<'_, Connection> {
    node.db.lock().expect("db lock")
}

fn require_network(node: &Node) -> AppResult<(String, String, String)> {
    let network_id = node
        .network_id()
        .ok_or_else(|| AppError::bad_request("node is not joined to a network"))?;
    let conn = conn_lock(node);
    let (name, owner_device_id): (String, String) = conn.query_row(
        "SELECT name, owner_device_id FROM networks WHERE network_id=?1",
        params![network_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok((network_id, name, owner_device_id))
}

async fn status(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let identity = node.identity();
    let network_id = node.network_id().unwrap_or_default();
    let conn = conn_lock(&node);
    let network: Option<(String, String, String)> = if network_id.is_empty() {
        None
    } else {
        conn.query_row(
            "SELECT network_id, name, owner_device_id FROM networks WHERE network_id=?1",
            params![network_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
    };
    drop(conn);
    let counts = stats(&node)?;
    let devices = device_rows(&node)?;
    Ok(Json(json!({
        "identity": {
            "device_id": identity.device_id,
            "name": identity.name,
            "public_key": identity.public_key,
        },
        "node": {
            "local_url": format!("http://127.0.0.1:{}", node.local_port),
            "peer_url": node.advertise_url(),
            "data_dir": node.data_dir,
            "version": env!("CARGO_PKG_VERSION"),
            "demo": node.demo_mode,
        },
        "network": network,
        "devices": devices,
        "stats": counts,
    })))
}

fn stats(node: &Node) -> AppResult<Value> {
    let conn = conn_lock(node);
    let count = |table: &str| -> AppResult<i64> {
        Ok(conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?)
    };
    Ok(json!({
        "events": count("events")?,
        "notes": count("notes")?,
        "tasks": count("tasks")?,
        "library_items": count("library_items")?,
        "conversations": count("conversations")?,
        "messages": count("messages")?,
        "files": count("files")?,
        "conflicts": count("note_conflicts")?,
    }))
}

fn device_rows(node: &Node) -> AppResult<Vec<Value>> {
    // Устройство, которое само пришло к нам, на связи, даже если наш запрос к нему не прошёл.
    let seen = sync::peers_seen(node);
    let conn = conn_lock(node);
    let mut stmt = conn.prepare(
        "SELECT d.device_id, d.name, d.status, d.address, d.joined_at, d.public_key, d.transport, d.lan_ip,
                s.last_success_at, s.last_error
         FROM devices d LEFT JOIN peer_sync s ON s.peer_device_id=d.device_id
         ORDER BY d.joined_at",
    )?;
    let rows = stmt.query_map([], |r| {
        let transport: String = r.get(6)?;
        let lan_ip: Option<String> = r.get(7)?;
        let in_lan = transport == "lan" && lan_ip.is_some();
        // Возможности канала: в LAN (WiFi/кабель) доступно всё, удалённо — мессенджинг и передача файлов частями.
        let capabilities = if in_lan {
            json!(["messaging", "file_transfer", "streaming", "calls"])
        } else if transport == "lan" {
            json!(["messaging", "file_transfer", "streaming"])
        } else {
            json!(["messaging", "file_transfer"])
        };
        let mut last_sync_at = r.get::<_, Option<String>>(8)?;
        let mut last_sync_error = r.get::<_, Option<String>>(9)?;
        let inbound = seen
            .get(&r.get::<_, String>(0)?)
            .and_then(|s| s.inbound_at)
            .and_then(|t| chrono::DateTime::from_timestamp(t, 0));
        if let Some(inbound) = inbound {
            let newer = last_sync_at
                .as_deref()
                .and_then(|v| chrono::DateTime::parse_from_rfc3339(v).ok())
                .is_none_or(|v| v < inbound);
            if newer {
                last_sync_at = Some(inbound.to_rfc3339());
                last_sync_error = None;
            }
        }
        Ok(json!({
            "device_id": r.get::<_, String>(0)?,
            "name": r.get::<_, String>(1)?,
            "status": r.get::<_, String>(2)?,
            "address": r.get::<_, Option<String>>(3)?,
            "joined_at": r.get::<_, String>(4)?,
            "public_key": r.get::<_, String>(5)?,
            "transport": transport,
            "lan_ip": lan_ip,
            "capabilities": capabilities,
            "last_sync_at": last_sync_at,
            "last_sync_error": last_sync_error,
        }))
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

async fn network_info(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let (network_id, name, owner_device_id) = require_network(&node)?;
    let invite = if owner_device_id == node.identity().device_id {
        let secret: String = {
            let conn = conn_lock(&node);
            conn.query_row(
                "SELECT invite_secret FROM networks WHERE network_id=?1",
                params![network_id],
                |r| r.get(0),
            )?
        };
        encode_invite(&sync::build_invite(
            &node,
            network_id.clone(),
            name.clone(),
            secret,
        )?)
    } else {
        String::new()
    };
    Ok(Json(
        json!({ "network_id": network_id, "name": name, "owner_device_id": owner_device_id, "invite_code": invite }),
    ))
}

#[derive(Deserialize)]
struct NetworkCreateRequest {
    #[serde(default = "default_network_name")]
    name: String,
}
fn default_network_name() -> String {
    "Personal network".to_string()
}

async fn network_create(
    State(node): State<Arc<Node>>,
    Json(body): Json<NetworkCreateRequest>,
) -> AppResult<Json<Value>> {
    let result = create_network(&node, body.name.trim())?;
    Ok(Json(result))
}

async fn network_lan_info(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let lan_ip = crate::discovery::local_ip();
    let advertise_url = node.advertise_url();
    let adv_host = advertise_url
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .split('/')
        .next()
        .unwrap_or("");
    let adv_host = if adv_host.starts_with('[') {
        adv_host
            .split(']')
            .next()
            .unwrap_or(adv_host)
            .trim_start_matches('[')
    } else {
        adv_host
            .rsplit_once(':')
            .map(|(h, _)| h)
            .unwrap_or(adv_host)
    };
    let advertised_on_lan = is_private_host(adv_host);
    let port = node.peer_port;
    let dport = crate::discovery::DISCOVERY_PORT;
    let is_windows = cfg!(windows);
    // Команды брандмауэра нужны только на Windows; на остальных системах все три — `null`.
    // `firewall_command` — своя сеть (LocalSubnet), всегда; `firewall_command_external` — доступ из интернета к
    // peer-порту, только когда узел сам принимает интернет (`reach::external_allowed`: «Доступ снаружи»,
    // публичный advertise_url, посредник); `firewall_command_remove_external` — вернуть как было, всегда.
    let exe = is_windows
        .then(|| {
            std::env::current_exe()
                .ok()
                .map(|p| p.to_string_lossy().to_string())
        })
        .flatten();
    let firewall_command = is_windows.then(|| lan_firewall_command(port, dport, exe.as_deref()));
    let firewall_command_external = (is_windows && crate::reach::external_allowed(&node))
        .then(|| external_firewall_command(port, exe.as_deref()));
    let firewall_command_remove_external =
        is_windows.then(|| remove_external_firewall_command(port));
    // Сторонние брандмауэры (ESET и т. п.): только сведения для предупреждения в помощи по локальной сети.
    let third_party_firewall = crate::netdiag::third_party_firewalls(false).await;
    Ok(Json(json!({
        "lan_ip": lan_ip,
        "advertise_url": advertise_url,
        "advertised_on_lan": advertised_on_lan,
        "peer_port": port,
        "discovery_port": dport,
        "peers": crate::discovery::list(&node),
        "is_windows": is_windows,
        "dual_stack": node.peer_dual_stack.load(std::sync::atomic::Ordering::Relaxed),
        "firewall_command": firewall_command,
        "firewall_command_external": firewall_command_external,
        "firewall_command_remove_external": firewall_command_remove_external,
        "third_party_firewall": third_party_firewall,
    })))
}

fn default_firewall_enabled() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FirewallHelperRequest {
    /// `lan` — правила своей сети (TCP peer-порт и UDP-обнаружение), `external` — доступ снаружи (TCP peer-порт).
    rule: String,
    /// Только для `external`: `true` — открыть, `false` — закрыть.
    #[serde(default = "default_firewall_enabled")]
    enabled: bool,
}

/// Правило брандмауэра через UAC-помощника (волна 5, блок 3): порты — свои (`node.peer_port` и UDP-обнаружение),
/// помощник сам собирает правило и ограничивает его своей программой. Взрослый владелец, на Windows; если помощник
/// ещё не запущен — одно окно UAC (запуск здесь — явное действие владельца по нажатию кнопки).
async fn network_firewall_helper(
    State(node): State<Arc<Node>>,
    Json(body): Json<FirewallHelperRequest>,
) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    let (op, args) = match body.rule.as_str() {
        "lan" => (
            "firewall_lan",
            json!({
                "peer_port": node.peer_port,
                "discovery_port": crate::discovery::DISCOVERY_PORT,
            }),
        ),
        "external" => (
            "firewall_external",
            json!({ "peer_port": node.peer_port, "enabled": body.enabled }),
        ),
        _ => return Err(AppError::bad_request("rule must be lan or external")),
    };
    // `started == false` — помощник не запустился (например, программа лежит в папке, куда можно писать без прав
    // администратора, или окно UAC отклонили). Отвечаем 200 с настоящей причиной и обоими языками: окна UAC в этот
    // момент не было, и говорить «подтвердите запрос Windows» нельзя.
    let (started, result) = blocking(move || -> AppResult<(bool, Value)> {
        let client = match node.syshelp_helper.current() {
            Some(c) => c,
            None => {
                let started = crate::syshelp::helper::start(&node, crate::syshelp::real_ops())?;
                match node.syshelp_helper.current() {
                    Some(c) => c,
                    None => return Ok((false, started)),
                }
            }
        };
        let done = client
            .call(op, args)
            .map_err(|e| AppError::bad_request(crate::syshelp::helper::call_error_text(&e)))?;
        Ok((true, done))
    })
    .await?;
    if started {
        return Ok(Json(result));
    }
    Ok(Json(json!({
        "ok": false,
        "changed": false,
        "helper_started": false,
        "status": result.get("status").cloned().unwrap_or(Value::Null),
        "reason": result.get("reason").cloned().unwrap_or(Value::Null),
        "message": result.get("message").cloned().unwrap_or(Value::Null),
        "message_en": result.get("message_en").cloned().unwrap_or(Value::Null),
    })))
}

/// Что знать до нажатия: сработает ли помощник и не общедоступная ли сеть (тогда правило своей сети не действует).
async fn network_firewall_elevated_info(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let network_public = crate::netdiag::network_is_public().await;
    let helper_available = blocking(move || -> AppResult<bool> {
        Ok(node.syshelp_helper.current().is_some() || crate::syshelp::helper::can_be_started())
    })
    .await?;
    Ok(Json(json!({
        "is_windows": cfg!(windows),
        "helper_available": helper_available,
        "network_public": network_public,
    })))
}

/// Команда брандмауэра для запуска с правами администратора: только из своих сборщиков и своих портов.
fn elevated_firewall_command(
    body: &FirewallHelperRequest,
    peer_port: u16,
    exe: Option<&str>,
) -> AppResult<String> {
    match body.rule.as_str() {
        "lan" => Ok(lan_firewall_command(
            peer_port,
            crate::discovery::DISCOVERY_PORT,
            exe,
        )),
        "external" if body.enabled => Ok(external_firewall_command(peer_port, exe)),
        "external" => Ok(remove_external_firewall_command(peer_port)),
        _ => Err(AppError::bad_request("rule must be lan or external")),
    }
}

fn elevated_firewall_answer(outcome: crate::firewall_elevate::Outcome) -> Value {
    use crate::firewall_elevate::Outcome;
    let (status, code, ru, en) = match outcome {
        Outcome::Done => (
            "done",
            Some(0),
            "Правило брандмауэра изменено.".to_string(),
            "The firewall rule was changed.".to_string(),
        ),
        Outcome::Cancelled => (
            "cancelled",
            None,
            "Запрос Windows отклонён, ничего не изменено.".to_string(),
            "The Windows prompt was declined; nothing was changed.".to_string(),
        ),
        Outcome::Failed(code) => (
            "failed",
            Some(code),
            format!("Windows не выполнила команду (код {code}), правило не изменено."),
            format!("Windows did not run the command (code {code}); the rule was not changed."),
        ),
        Outcome::TimedOut => (
            "timeout",
            None,
            "Команда не закончилась вовремя. Проверьте сеть ещё раз через минуту.".to_string(),
            "The command did not finish in time. Check the network again in a minute.".to_string(),
        ),
        Outcome::NotStarted(why) => (
            "not_started",
            None,
            format!("Не удалось запустить команду: {why}."),
            "The command could not be started.".to_string(),
        ),
    };
    json!({"ok": status == "done", "status": status, "exit_code": code, "message": ru, "message_en": en})
}

/// Правило брандмауэра без помощника: окно UAC и системный PowerShell ([`crate::firewall_elevate`]). Только взрослый;
/// тип сети не меняется.
async fn network_firewall_elevated(
    State(node): State<Arc<Node>>,
    Json(body): Json<FirewallHelperRequest>,
) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    let exe = std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().to_string());
    let command = elevated_firewall_command(&body, node.peer_port, exe.as_deref())?;
    // Одно окно UAC за раз: повторное нажатие не складывает запросы друг на друга.
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if BUSY.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return Err(AppError::conflict(
            "a Windows prompt is already waiting for an answer",
        ));
    }
    let outcome = tokio::task::spawn_blocking(move || crate::firewall_elevate::run(&command)).await;
    BUSY.store(false, std::sync::atomic::Ordering::SeqCst);
    let outcome =
        outcome.map_err(|e| AppError::internal(format!("background task failed: {e}")))?;
    Ok(Json(elevated_firewall_answer(outcome)))
}

/// Символы, которые PowerShell считает одинарной кавычкой: `'` и типографские U+2018–U+201B.
const PS_SINGLE_QUOTES: [char; 5] = ['\'', '\u{2018}', '\u{2019}', '\u{201A}', '\u{201B}'];

/// Строка в одинарных кавычках PowerShell: каждая кавычка-символ удваивается (внутри `'…'` нет других
/// спецсимволов: `$`, `` ` `` и двойные кавычки не раскрываются).
pub(crate) fn ps_single_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        if PS_SINGLE_QUOTES.contains(&c) {
            out.push(c);
        }
        out.push(c);
    }
    out.push('\'');
    out
}

/// Команда PowerShell для правил брандмауэра Windows (только текст для копирования владельцем):
/// прежние правила с теми же именами удаляются, новые разрешают вход только из локальной подсети
/// (`-RemoteAddress LocalSubnet`) в частных и доменных сетях; при известном пути — только этой программе.
pub(crate) fn lan_firewall_command(
    peer_port: u16,
    discovery_port: u16,
    exe: Option<&str>,
) -> String {
    let rule = |name: String, proto: &str, port: u16| {
        firewall_rule(
            &name,
            proto,
            port,
            " -RemoteAddress LocalSubnet",
            "Private,Domain",
            exe,
        )
    };
    format!(
        "{}; {}",
        rule(
            format!("MultiStation LAN TCP {peer_port}"),
            "TCP",
            peer_port
        ),
        rule(
            format!("MultiStation Discovery UDP {discovery_port}"),
            "UDP",
            discovery_port
        )
    )
}

/// Имя внешнего правила: своё на каждый peer-порт, чтобы два узла на одном ПК не удаляли правила друг друга.
fn external_rule_name(peer_port: u16) -> String {
    format!("MultiStation external TCP {peer_port}")
}

/// Команда PowerShell «Доступ снаружи»: одно правило только для TCP peer-порта, без `-RemoteAddress`
/// (любой адрес, в том числе интернет) и с профилем Public — входящие из интернета часто приходят в сеть,
/// которую Windows считает общедоступной. Обнаружение (UDP) наружу не открывается. Узел при этом сам
/// отклоняет интернет, пока «Доступ снаружи» выключен (`dos_guard`), так что правило — второй слой, а не первый.
pub(crate) fn external_firewall_command(peer_port: u16, exe: Option<&str>) -> String {
    format!(
        "<# MultiStation: доступ из интернета к peer-порту TCP {peer_port} (любые адреса, профили Private,Domain,Public). \
         Вернуть как было: Remove-NetFirewallRule -DisplayName '{name}' #> {rule}",
        name = external_rule_name(peer_port),
        rule = firewall_rule(&external_rule_name(peer_port), "TCP", peer_port, "", "Private,Domain,Public", exe)
    )
}

/// Команда PowerShell, удаляющая внешнее правило (возврат к доступу только из своей сети).
pub(crate) fn remove_external_firewall_command(peer_port: u16) -> String {
    format!(
        "<# MultiStation: закрыть доступ из интернета к peer-порту TCP {peer_port}; правила своей сети остаются #> \
         Remove-NetFirewallRule -DisplayName '{}' -ErrorAction SilentlyContinue",
        external_rule_name(peer_port)
    )
}

/// Одно входящее правило: прежнее с тем же именем удаляется, затем создаётся новое; путь программы — в
/// одинарных кавычках PowerShell (`ps_single_quoted`).
fn firewall_rule(
    name: &str,
    proto: &str,
    port: u16,
    remote: &str,
    profiles: &str,
    exe: Option<&str>,
) -> String {
    let exe_part = exe
        .filter(|e| !e.is_empty())
        .map(|e| format!(" -Program {}", ps_single_quoted(e)))
        .unwrap_or_default();
    format!(
        "Remove-NetFirewallRule -DisplayName '{name}' -ErrorAction SilentlyContinue; \
         New-NetFirewallRule -DisplayName '{name}' -Direction Inbound -Action Allow -Protocol {proto} \
         -LocalPort {port}{remote} -Profile {profiles}{exe_part}"
    )
}

async fn network_invite(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    Ok(Json(create_invite(&node)?))
}

#[derive(Deserialize)]
struct JoinRequest {
    invite_code: String,
}

async fn network_join(
    State(node): State<Arc<Node>>,
    Json(body): Json<JoinRequest>,
) -> AppResult<Json<Value>> {
    let result = sync::join_network(Arc::clone(&node), &body.invite_code).await?;
    if result.get("pending").and_then(Value::as_bool) == Some(true) {
        return Ok(Json(json!({ "join": result, "sync": json!([]) })));
    }
    let sync_result = match sync_all(&node).await {
        Ok(results) => json!(results),
        Err(e) => json!([{ "success": false, "error": e.message }]),
    };
    Ok(Json(json!({ "join": result, "sync": sync_result })))
}

#[derive(Deserialize)]
struct SyncRunRequest {
    #[serde(default)]
    peer_id: Option<String>,
}

/// Приложение вернулось на экран: обменяться с семьёй сейчас, не дожидаясь интервала.
async fn sync_nudge(State(node): State<Arc<Node>>) -> Json<Value> {
    node.sync_nudge.notify_one();
    Json(json!({ "ok": true }))
}

async fn sync_run(
    State(node): State<Arc<Node>>,
    body: Option<Json<SyncRunRequest>>,
) -> AppResult<Json<Value>> {
    let (network_id, _, _) = require_network(&node)?;
    // Ручной запуск занимает ту же метку, что и фоновый проход: параллельно они не идут.
    let _guard = sync::BgSyncGuard::acquire_or_share(&node.bg_sync);
    let result = match body.and_then(|Json(v)| v.peer_id) {
        Some(peer_id) => {
            let address = {
                let conn = conn_lock(&node);
                conn.query_row(
                    "SELECT address FROM devices WHERE device_id=?1 AND status='active'",
                    params![peer_id],
                    |r| r.get::<_, Option<String>>(0),
                )
                .optional()?
                .flatten()
                .ok_or_else(|| AppError::not_found("peer not found or has no address"))?
            };
            vec![sync_peer(&node, &network_id, &peer_id, &address).await]
        }
        None => sync_all(&node).await?,
    };
    Ok(Json(json!({ "results": result })))
}

async fn devices(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let rows = device_rows(&node)?;
    Ok(Json(json!({ "devices": rows })))
}

async fn device_revoke(
    State(node): State<Arc<Node>>,
    Path(device_id): Path<String>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let (network_id, _, owner_device_id) = require_network(&node)?;
    let identity = node.identity();
    if identity.device_id != owner_device_id {
        return Err(AppError::forbidden(
            "only the network owner can revoke devices",
        ));
    }
    if device_id == owner_device_id {
        return Err(AppError::forbidden("the owner device cannot be revoked"));
    }
    {
        let conn = conn_lock(&node);
        let exists: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM devices WHERE device_id=?1 AND network_id=?2 AND device_id<>?3",
                params![device_id, network_id, owner_device_id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(AppError::not_found("device not found"));
        }
    }
    with_proof(&body, |p| security::confirm(&node, p))?;
    let event = create_local_event(
        &node,
        "device",
        "revoke",
        &device_id,
        json!({
            "device_id": device_id,
            "revoked_at": crypto::now_rfc3339(),
            "reason": "revoked by owner",
        }),
    )?;
    crate::applog::important(
        &node,
        "warn",
        "devices",
        "Устройство отключено владельцем сети",
        &device_id,
    );
    // Отключённое устройство знало ключ семьи и секрет приглашений: выпускаются новые (событие отзыва выше
    // запечатано прежним ключом, чтобы его прочли и те, кто новый ещё не получил).
    crate::family_keys::rotate(&node)?;
    // Отключённое устройство знало ключ контактов семьи: заменяем его и уведомляем контакты.
    crate::contacts::rotate_after_revoke(&node).await;
    Ok(Json(json!({ "revoked": true, "event_id": event.event_id })))
}

/// «Потеряно или чужое, отключите»: с любого устройства, в том числе детского. Само ничего не отключает.
async fn family_report(State(node): State<Arc<Node>>, body: Bytes) -> AppResult<Json<Value>> {
    let (network_id, _, _) = require_network(&node)?;
    let parsed = body_json(&body);
    let device_id = parsed
        .get("device_id")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::bad_request("device_id is required"))?;
    let name: String = {
        let conn = conn_lock(&node);
        conn.query_row(
            "SELECT name FROM devices WHERE device_id=?1 AND network_id=?2 AND status='active'",
            params![device_id, network_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| AppError::not_found("device not found"))?
    };
    create_local_event(
        &node,
        "device_report",
        "add",
        device_id,
        json!({ "device_id": device_id, "name": name, "reporter": node.identity().name }),
    )?;
    Ok(Json(json!({ "ok": true })))
}

async fn family_ownership(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let (network_id, _, owner_device_id) = require_network(&node)?;
    let me = node.identity().device_id;
    let conn = conn_lock(&node);
    let current = crate::ownership::bundle(&conn);
    let voters = crate::ownership::voters(&conn, &network_id)?;
    let votes: Vec<Value> = current
        .votes
        .iter()
        .filter(|v| !v.to.is_empty() && voters.contains(&v.by) && voters.contains(&v.to))
        .map(|v| json!({ "by": v.by, "to": v.to }))
        .collect();
    Ok(Json(json!({
        "voters": voters,
        "unconfirmed": crate::ownership::unconfirmed_adults(&conn, &network_id)?,
        "votes_needed": crate::ownership::votes_needed(voters.len()),
        "votes": votes,
        "me": me,
        "owner_device_id": owner_device_id,
        "backup_device_id": current.backup.map(|b| b.to).filter(|to| !to.is_empty()),
        "has_recovery_code": current.recovery.is_some(),
        "outdated": crate::ownership::outdated(&conn, &network_id, &me)?,
    })))
}

/// Голос за новое главное; `device_id: null` отзывает голос.
async fn family_vote(State(node): State<Arc<Node>>, body: Bytes) -> AppResult<Json<Value>> {
    let parsed = body_json(&body);
    crate::child_mode::require_adult(&node, "family vote")?;
    with_proof(&body, |p| security::confirm(&node, p))?;
    crate::child_mode::publish_role(&node)?;
    crate::ownership::vote(&node, parsed.get("device_id").and_then(Value::as_str))?;
    sync_soon(&node);
    Ok(Json(json!({ "ok": true })))
}

async fn family_confirm_adult(
    State(node): State<Arc<Node>>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    crate::child_mode::require_adult(&node, "family role")?;
    with_proof(&body, |p| security::confirm(&node, p))?;
    let parsed = body_json(&body);
    let device_id = parsed
        .get("device_id")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::bad_request("device_id is required"))?;
    crate::child_mode::confirm_adult(&node, device_id)?;
    sync_soon(&node);
    Ok(Json(json!({ "ok": true })))
}

async fn family_passport(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    crate::child_mode::require_adult(&node, "family passport")?;
    Ok(Json(crate::passport::status(&node)?))
}

async fn family_passport_export(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    crate::child_mode::require_adult(&node, "family passport")?;
    Ok(Json(crate::passport::export(&node)?))
}

async fn family_passport_restore(
    State(node): State<Arc<Node>>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    crate::child_mode::require_adult(&node, "family passport")?;
    with_proof(&body, |p| security::confirm(&node, p))?;
    let parsed = body_json(&body);
    let text = |key: &str| {
        parsed
            .get(key)
            .and_then(Value::as_str)
            .ok_or_else(|| AppError::bad_request("data and code are required"))
    };
    let data = crypto::b64_decode(text("data")?)?;
    Ok(Json(crate::passport::restore(&node, &data, text("code")?)?))
}

/// Голос не событие журнала: сразу обходим семью, а не ждём плановой синхронизации.
fn sync_soon(node: &Arc<Node>) {
    let node = Arc::clone(node);
    tokio::spawn(async move {
        let _ = crate::sync::sync_all(&node).await;
    });
}

/// Главное устройство назначает запасное; `device_id: null` снимает назначение.
async fn family_backup(State(node): State<Arc<Node>>, body: Bytes) -> AppResult<Json<Value>> {
    let parsed = body_json(&body);
    crate::child_mode::require_adult(&node, "family management")?;
    with_proof(&body, |p| security::confirm(&node, p))?;
    crate::ownership::designate(&node, parsed.get("device_id").and_then(Value::as_str))?;
    Ok(Json(json!({ "ok": true })))
}

async fn family_transfer(State(node): State<Arc<Node>>, body: Bytes) -> AppResult<Json<Value>> {
    let parsed = body_json(&body);
    let to = parsed
        .get("device_id")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::bad_request("device_id is required"))?;
    crate::child_mode::require_adult(&node, "family management")?;
    with_proof(&body, |p| security::confirm(&node, p))?;
    crate::ownership::transfer(&node, to)?;
    Ok(Json(json!({ "ok": true })))
}

async fn family_recovery_code(
    State(node): State<Arc<Node>>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    crate::child_mode::require_adult(&node, "family management")?;
    with_proof(&body, |p| security::confirm(&node, p))?;
    Ok(Json(
        json!({ "code": crate::ownership::new_recovery_code(&node)? }),
    ))
}

/// Главное потеряно или взломано: объявляет запасное, а с кодом восстановления — любое устройство семьи
/// (код доказывает, что за ним взрослый, поэтому детский профиль здесь не мешает).
async fn family_takeover(State(node): State<Arc<Node>>, body: Bytes) -> AppResult<Json<Value>> {
    let parsed = body_json(&body);
    let code = parsed
        .get("code")
        .and_then(Value::as_str)
        .filter(|c| !c.trim().is_empty());
    if code.is_none() {
        crate::child_mode::require_adult(&node, "family takeover")?;
        with_proof(&body, |p| security::confirm(&node, p))?;
    }
    crate::ownership::takeover(&node, code)?;
    // Отключённое устройство знало ключ контактов семьи.
    crate::contacts::rotate_after_revoke(&node).await;
    Ok(Json(json!({ "ok": true })))
}

async fn device_approve(
    State(node): State<Arc<Node>>,
    Path(device_id): Path<String>,
) -> AppResult<Json<Value>> {
    let (network_id, _, owner_device_id) = require_network(&node)?;
    if node.identity().device_id != owner_device_id {
        return Err(AppError::forbidden(
            "only the network owner can approve devices",
        ));
    }
    let (name, public_key, address, transport, lan_ip): (
        String,
        String,
        Option<String>,
        String,
        Option<String>,
    ) = {
        let conn = conn_lock(&node);
        conn.query_row(
            "SELECT name, public_key, address, transport, lan_ip FROM devices WHERE device_id=?1 AND network_id=?2 AND status='pending'",
            params![device_id, network_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?
        .ok_or_else(|| AppError::not_found("pending device not found"))?
    };
    let joined_at = crypto::now_rfc3339();
    {
        let mut conn = node.db.lock().expect("db lock");
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE devices SET status='active' WHERE device_id=?1",
            params![device_id],
        )?;
        let event = crate::events::create_local_event_tx(
            &node,
            &tx,
            "device",
            "add",
            &device_id,
            json!({
                "device_id": device_id,
                "name": name,
                "public_key": public_key,
                "address": address.unwrap_or_default(),
                "joined_at": joined_at,
                "transport": transport,
                "lan_ip": lan_ip,
            }),
        );
        if let Err(e) = event {
            tx.rollback()?;
            return Err(e);
        }
        tx.commit()?;
    }
    crate::applog::important(
        &node,
        "info",
        "devices",
        "Устройство подключено к сети",
        &name,
    );
    Ok(Json(json!({ "approved": true, "device_id": device_id })))
}

async fn device_reject(
    State(node): State<Arc<Node>>,
    Path(device_id): Path<String>,
) -> AppResult<Json<Value>> {
    let (network_id, _, owner_device_id) = require_network(&node)?;
    if node.identity().device_id != owner_device_id {
        return Err(AppError::forbidden(
            "only the network owner can reject join requests",
        ));
    }
    let conn = conn_lock(&node);
    let removed = conn.execute(
        "DELETE FROM devices WHERE device_id=?1 AND network_id=?2 AND status='pending'",
        params![device_id, network_id],
    )?;
    if removed == 0 {
        return Err(AppError::not_found("pending device not found"));
    }
    drop(conn);
    crate::applog::important(
        &node,
        "info",
        "devices",
        "Запрос на подключение отклонён",
        &device_id,
    );
    Ok(Json(json!({ "rejected": true, "device_id": device_id })))
}

async fn platform_info() -> Json<Value> {
    Json(crate::platform::info())
}

async fn release_status(State(node): State<Arc<Node>>) -> Json<Value> {
    Json(crate::release::self_check(&node.data_dir))
}

async fn parent_status(State(node): State<Arc<Node>>) -> Json<Value> {
    Json(crate::vault::status(&node))
}

async fn parent_password(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let new = body
        .get("password")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::bad_request("password is required"))?;
    let old = body.get("old_password").and_then(|v| v.as_str());
    Ok(Json(crate::vault::set_password(&node, new, old)?))
}

async fn parent_unlock(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let password = body
        .get("password")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::bad_request("password is required"))?;
    Ok(Json(crate::vault::unlock(&node, password)?))
}

async fn parent_lock(State(node): State<Arc<Node>>) -> Json<Value> {
    Json(crate::vault::lock(&node))
}

async fn roles_policy_get(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let key = node.identity().private_key_b64;
    let stored: Option<(String, String)> = {
        let conn = conn_lock(&node);
        let mut stmt = conn.prepare("SELECT policy, signature FROM role_policy WHERE id = 1")?;
        let mut rows =
            stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        match rows.next() {
            Some(row) => Some(row?),
            None => None,
        }
    };
    match stored {
        Some((policy, signature)) if crate::roles::verify_policy(&key, &policy, &signature) => {
            let parsed: Value = serde_json::from_str(&policy).unwrap_or_else(|_| json!({}));
            Ok(Json(json!({
                "configured": true,
                "valid": true,
                "state": "policy_ok",
                "policy": parsed,
            })))
        }
        Some(_) => Ok(Json(json!({
            "configured": true,
            "valid": false,
            "state": "policy_not_received",
            "policy": crate::roles::default_policy(),
        }))),
        None => Ok(Json(json!({
            "configured": false,
            "valid": false,
            "state": "not_configured",
            "policy": crate::roles::unconfigured_policy(),
        }))),
    }
}

async fn roles_policy_put(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let role = crate::roles::parse_role(&body)?;
    crate::vault::require_parent(&node)?;
    if role != crate::roles::ROLE_ADULT {
        crate::release::require_official_for_restricted(&node.data_dir)?;
    }
    if role != crate::roles::ROLE_ADULT && !crate::vault::has_password(&node) {
        return Err(AppError::bad_request(
            "set a parent password before assigning a restricted role",
        ));
    }
    let canonical = crate::roles::build_policy(&role, &body);
    let key = node.identity().private_key_b64;
    let signature = crate::roles::sign_policy(&key, &canonical);
    let now = now_str();
    {
        let conn = conn_lock(&node);
        conn.execute(
            "INSERT INTO role_policy(id, policy, signature, updated_at) VALUES(1, ?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET policy = excluded.policy, signature = excluded.signature, updated_at = excluded.updated_at",
            params![canonical, signature, now],
        )?;
    }
    crate::applog::important(
        &node,
        "info",
        "security",
        &format!("Роль устройства: {role}"),
        "",
    );
    // Семья узнаёт роль из журнала: закрепление и модерацию от детского устройства она не применяет.
    if let Err(e) = crate::child_mode::publish_role(&node) {
        crate::applog::temp(
            &node,
            "security",
            "Роль не записана в журнал семьи",
            &e.message,
        );
    }
    let parsed: Value = serde_json::from_str(&canonical).unwrap_or_else(|_| json!({}));
    Ok(Json(json!({
        "configured": true,
        "valid": true,
        "state": "policy_ok",
        "policy": parsed,
        "signature": signature,
    })))
}

async fn roles_blocks_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let conn = conn_lock(&node);
    let mut stmt = conn.prepare("SELECT id, actor, action, target, reason, created_at FROM role_blocks ORDER BY id DESC LIMIT 200")?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({
            "id": r.get::<_, i64>(0)?,
            "actor": r.get::<_, String>(1)?,
            "action": r.get::<_, String>(2)?,
            "target": r.get::<_, String>(3)?,
            "reason": r.get::<_, String>(4)?,
            "created_at": r.get::<_, String>(5)?,
        }))
    })?;
    let items = rows.collect::<Result<Vec<_>, _>>()?;
    Ok(Json(json!({ "items": items })))
}

const MAX_BLOCK_FIELD: usize = 256;
const MAX_BLOCK_ROWS: i64 = 2000;

async fn roles_block_add(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    // Кто действовал, решает узел по своей роли, а не поле `actor` запроса: запись нельзя выдать за чужую.
    let actor = crate::roles::effective_role(&node);
    let action = body
        .get("action")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::bad_request("action is required"))?
        .chars()
        .take(MAX_BLOCK_FIELD)
        .collect::<String>();
    let target: String = body
        .get("target")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .chars()
        .take(MAX_BLOCK_FIELD)
        .collect();
    let reason: String = body
        .get("reason")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .chars()
        .take(MAX_BLOCK_FIELD)
        .collect();
    let now = now_str();
    let conn = conn_lock(&node);
    conn.execute(
        "INSERT INTO role_blocks(actor, action, target, reason, created_at) VALUES(?1, ?2, ?3, ?4, ?5)",
        params![actor, action, target, reason, now],
    )?;
    conn.execute(
        "DELETE FROM role_blocks WHERE rowid <= (SELECT MAX(rowid) FROM role_blocks) - ?1",
        params![MAX_BLOCK_ROWS],
    )?;
    Ok(Json(json!({ "logged": true })))
}

async fn discovery_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    Ok(Json(json!({ "peers": crate::discovery::list(&node) })))
}

/// Приватные диапазоны (RFC 1918/4193, .local, localhost) считаем локальной сетью.
fn is_private_host(host: &str) -> bool {
    let host = host.trim().trim_end_matches('.');
    if host.eq_ignore_ascii_case("localhost") || host.ends_with(".local") {
        return true;
    }
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => v4.is_private() || v4.is_loopback() || v4.is_link_local(),
        Ok(IpAddr::V6(v6)) => v6.is_loopback() || (v6.segments()[0] & 0xffc0) == 0xfc00,
        Err(_) => false,
    }
}

/// Yggdrasil-адрес: диапазон 200::/7 (200-3ff).
fn is_ygg_host(host: &str) -> bool {
    host.trim_matches(|c| c == '[' || c == ']')
        .parse::<IpAddr>()
        .ok()
        .and_then(|ip| match ip {
            IpAddr::V6(v6) => Some(v6.segments()[0] & 0xfe00 == 0x0200),
            IpAddr::V4(_) => None,
        })
        .unwrap_or(false)
}

fn classify_host(host: &str) -> &'static str {
    if host.ends_with(".onion") {
        "onion"
    } else if is_ygg_host(host) {
        "ygg"
    } else if is_private_host(host) {
        "lan"
    } else {
        "remote"
    }
}

/// Возможности канала по классу транспорта.
fn device_capabilities(transport: &str, lan_confirmed: bool) -> Value {
    match (transport, lan_confirmed) {
        ("lan", true) => json!(["messaging", "file_transfer", "streaming", "calls"]),
        ("lan", false) => json!(["messaging", "file_transfer", "streaming"]),
        // Через Yggdrasil/Tor стриминг и звонки пока недоступны: канал узкий.
        ("ygg", _) | ("onion", _) => json!(["messaging", "file_transfer"]),
        _ => json!(["messaging", "file_transfer"]),
    }
}

async fn device_set_address(
    State(node): State<Arc<Node>>,
    Path(device_id): Path<String>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let parsed = body_json(&body);
    let address = body_str(&parsed, "address")
        .map(|a| a.trim().trim_end_matches('/').to_string())
        .filter(|a| a.starts_with("http://") || a.starts_with("https://"))
        .ok_or_else(|| AppError::bad_request("address must start with http:// or https://"))?;
    let my_id = node.identity().device_id;
    if device_id == my_id {
        return Err(AppError::bad_request(
            "cannot change the address of this node",
        ));
    }
    {
        let conn = conn_lock(&node);
        let exists: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM devices WHERE device_id=?1 AND status='active'",
                params![device_id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(AppError::not_found("active device not found"));
        }
    }
    crate::discovery::probe(Arc::clone(&node), &device_id, &address)
        .await
        .map_err(AppError::bad_request)?;
    let host = reqwest::Url::parse(&address)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_string()))
        .unwrap_or_default();
    let transport = match body_str(&parsed, "transport").as_deref() {
        Some("lan") => "lan",
        Some("remote") => "remote",
        _ => classify_host(&host),
    };
    let lan_ip = if transport == "lan" {
        Some(host.clone())
    } else {
        None
    };
    let (device_name, public_key): (String, String) = {
        let conn = conn_lock(&node);
        conn.query_row(
            "SELECT name, public_key FROM devices WHERE device_id=?1",
            params![device_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?
    };
    {
        let conn = conn_lock(&node);
        conn.execute(
            "UPDATE devices SET address=?2, transport=?3, lan_ip=?4 WHERE device_id=?1",
            params![device_id, address, transport, lan_ip],
        )?;
    }
    // Пересылаем обновлённые transport/lan_ip другим узлам через событие device/add (идемпотентный upsert).
    let _ = create_local_event(
        &node,
        "device",
        "add",
        &device_id,
        json!({
            "device_id": device_id,
            "name": device_name,
            "public_key": public_key,
            "address": address,
            "joined_at": crypto::now_rfc3339(),
            "transport": transport,
            "lan_ip": lan_ip,
        }),
    )?;
    Ok(Json(json!({
        "device_id": device_id,
        "address": address,
        "transport": transport,
        "lan_ip": lan_ip,
        "capabilities": device_capabilities(transport, lan_ip.is_some()),
        "updated": true,
    })))
}

// External media sources: direct stream URLs (MP4/WebM/MP3/…, HLS where browser supports it)

fn media_kind(url: &str) -> &'static str {
    let path = reqwest::Url::parse(url)
        .map(|u| u.path().to_lowercase())
        .unwrap_or_default();
    let ext = path.rsplit('.').next().unwrap_or("");
    match ext {
        "mp3" | "wav" | "ogg" | "oga" | "m4a" | "flac" | "aac" | "opus" => "audio",
        "m3u8" => "hls",
        _ => "video",
    }
}

async fn media_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let conn = conn_lock(&node);
    let mut stmt = conn.prepare(
        "SELECT source_id, title, url, kind, created_at FROM media_sources ORDER BY created_at DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({
            "source_id": r.get::<_, String>(0)?,
            "title": r.get::<_, String>(1)?,
            "url": r.get::<_, String>(2)?,
            "kind": r.get::<_, String>(3)?,
            "created_at": r.get::<_, String>(4)?,
        }))
    })?;
    let out = rows.collect::<Result<Vec<_>, _>>()?;
    Ok(Json(json!({ "sources": out })))
}

async fn media_add(State(node): State<Arc<Node>>, body: Bytes) -> AppResult<Json<Value>> {
    let parsed = body_json(&body);
    let url = body_str(&parsed, "url")
        .map(|u| u.trim().to_string())
        .unwrap_or_default();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(AppError::bad_request(
            "stream URL must start with http:// or https://",
        ));
    }
    let parsed_url = reqwest::Url::parse(&url).map_err(|_| AppError::bad_request("invalid URL"))?;
    let derived_title = parsed_url
        .path_segments()
        .and_then(|mut s| s.next_back())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| parsed_url.host_str().unwrap_or("Поток"))
        .to_string();
    let title = body_str(&parsed, "title")
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or(derived_title);
    let kind = media_kind(&url);
    let source_id = uuid::Uuid::new_v4().to_string();
    let now = crypto::now_rfc3339();
    {
        let conn = conn_lock(&node);
        conn.execute(
            "INSERT INTO media_sources(source_id, title, url, kind, created_at) VALUES(?1, ?2, ?3, ?4, ?5)",
            params![source_id, title, url, kind, now],
        )?;
    }
    Ok(Json(json!({
        "source_id": source_id,
        "title": title,
        "url": url,
        "kind": kind,
        "created_at": now,
    })))
}

async fn media_delete(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let conn = conn_lock(&node);
    let removed = conn.execute("DELETE FROM media_sources WHERE source_id=?1", params![id])?;
    if removed == 0 {
        return Err(AppError::not_found("media source not found"));
    }
    Ok(Json(json!({ "deleted": true })))
}

// Local media library: video/audio files indexed from the disk, streamed with Range support.

struct LocalMediaRow {
    id: String,
    title: String,
    kind: String,
    size: i64,
    created_at: String,
    path: String,
    tag_title: String,
    artist: String,
    album: String,
    year: Option<i64>,
    track: Option<i64>,
    duration: f64,
    has_cover: bool,
    mtime: i64,
    position: f64,
    folder: String,
}

impl LocalMediaRow {
    fn folder(&self) -> String {
        if self.path.starts_with("content:") {
            self.folder.clone()
        } else {
            std::path::Path::new(&self.path)
                .parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        }
    }

    fn into_json(self) -> Value {
        let folder = self.folder();
        let android = self.path.starts_with("content:");
        let video = self.kind == "video";
        let id = self.id;
        json!({
            "folder": folder,
            "title": self.title,
            "kind": self.kind,
            "size": self.size,
            "created_at": self.created_at,
            "stream_url": format!("/api/media/local/{id}/stream"),
            "download_url": format!("/api/media/local/{id}/download"),
            "tag_title": self.tag_title,
            "artist": self.artist,
            "album": self.album,
            "year": self.year,
            "track": self.track,
            "duration": self.duration,
            "cover_url": if self.has_cover || (video && android) { Some(format!("/api/media/local/{id}/cover")) } else { None },
            "mtime": self.mtime,
            "position": self.position,
            "id": id,
        })
    }
}

fn local_media_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<LocalMediaRow> {
    Ok(LocalMediaRow {
        id: r.get(0)?,
        title: r.get(1)?,
        kind: r.get(2)?,
        size: r.get(3)?,
        created_at: r.get(4)?,
        path: r.get(5)?,
        tag_title: r.get(6)?,
        artist: r.get(7)?,
        album: r.get(8)?,
        year: r.get(9)?,
        track: r.get(10)?,
        duration: r.get(11)?,
        has_cover: r.get::<_, i64>(12)? != 0,
        mtime: r.get(13)?,
        position: r.get::<_, Option<f64>>(14)?.unwrap_or(0.0),
        folder: r.get(15)?,
    })
}

async fn local_media_list(
    State(node): State<Arc<Node>>,
    axum::extract::Query(page): axum::extract::Query<crate::photos::Page>,
) -> AppResult<Json<Value>> {
    // Детский профиль не видит файлы из запрещённых родителем папок (полный путь — только в базе).
    let policy = crate::child_mode::child_policy(&node);
    let blocked = policy.map(|p| crate::roles::BlockedPaths::from_policy(&p));
    let limit = match page.limit {
        Some(l) => l.min(i64::MAX as usize) as i64,
        None => -1,
    };
    let offset = page.offset.min(i64::MAX as usize) as i64;
    // Полный путь файла наружу не отдаём: он остаётся только в базе узла.
    const SELECT: &str = "SELECT id, title, kind, size, created_at, path, tag_title, artist, album, year, track, duration, has_cover, mtime, (SELECT position FROM media_positions WHERE media_id=local_media.id), folder FROM local_media";
    // Страница режется по каждому виду отдельно: иначе первую целиком заняла бы музыка, и видео ждало бы остатка.
    let (items, total): (Vec<Value>, usize) = if let Some(blocked) =
        blocked.filter(|b| !b.is_empty())
    {
        let rows: Vec<LocalMediaRow> = {
            let conn = conn_lock(&node);
            let mut stmt = conn.prepare(&format!("{SELECT} ORDER BY kind, title"))?;
            let rows = stmt.query_map([], local_media_row)?;
            rows.collect::<Result<_, _>>()?
        };
        let rows: Vec<LocalMediaRow> = rows
            .into_iter()
            .filter(|row| {
                if row.path.starts_with("content:") {
                    blocked.allows_store_folder(&row.folder())
                } else {
                    blocked.allows(&row.path)
                }
            })
            .collect();
        let total = rows.len();
        let mut by_kind: std::collections::BTreeMap<String, Vec<LocalMediaRow>> =
            Default::default();
        for row in rows {
            by_kind.entry(row.kind.clone()).or_default().push(row);
        }
        let items = by_kind
            .into_values()
            .flat_map(|rows| {
                rows.into_iter()
                    .skip(page.offset)
                    .take(page.limit.unwrap_or(usize::MAX))
            })
            .map(LocalMediaRow::into_json)
            .collect();
        (items, total)
    } else {
        let conn = conn_lock(&node);
        let total: i64 = conn.query_row("SELECT COUNT(*) FROM local_media", [], |r| r.get(0))?;
        let kinds: Vec<String> = {
            let mut stmt = conn.prepare("SELECT DISTINCT kind FROM local_media ORDER BY kind")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            rows.collect::<Result<_, _>>()?
        };
        let mut items = Vec::new();
        let mut stmt = conn.prepare(&format!(
            "{SELECT} WHERE kind=?1 ORDER BY title LIMIT ?2 OFFSET ?3"
        ))?;
        for kind in kinds {
            let rows = stmt.query_map(params![kind, limit, offset], local_media_row)?;
            for row in rows {
                items.push(row?.into_json());
            }
        }
        (items, total.max(0) as usize)
    };
    // Теги новых файлов разбираются в фоне; клиент обновляет список, пока `tags_pending` > 0.
    let pending = crate::media_tags::pending(&node);
    if pending > 0 {
        crate::media_tags::spawn_backfill(Arc::clone(&node));
    }
    Ok(Json(
        json!({ "items": items, "total": total, "tags_pending": pending }),
    ))
}

/// Показывает файл в проводнике (Windows) или открывает его папку: копировать файл «себе» не нужно, он уже на этом компьютере.
async fn local_media_reveal(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let path: String = {
        let conn = conn_lock(&node);
        conn.query_row(
            "SELECT path FROM local_media WHERE id=?1",
            params![id],
            |r| r.get(0),
        )
        .map_err(|_| AppError::not_found("media entry not found"))?
    };
    if path.starts_with("content:") {
        return Err(AppError::bad_request(
            "this file has no folder on this device",
        ));
    }
    let p = std::path::Path::new(&path);
    if !p.exists() {
        return Err(AppError::not_found("media file is no longer on disk"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        crate::winopen::run(crate::winopen::minimized(&node), || {
            let _ = std::process::Command::new("explorer")
                .raw_arg(format!("/select,\"{}\"", path.replace('/', "\\")))
                .spawn();
        });
    }
    #[cfg(not(windows))]
    {
        let dir = p
            .parent()
            .map(|d| d.to_path_buf())
            .unwrap_or_else(|| p.to_path_buf());
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        let _ = std::process::Command::new(opener).arg(dir).spawn();
    }
    Ok(Json(json!({ "ok": true })))
}

/// Заносит в медиатеку всё видео и музыку из снимка MediaStore — любого размера.
fn index_media_store(node: &Node) -> AppResult<()> {
    let snap = crate::media_bridge::snapshot();
    node.media_scan
        .start_indexing(snap.videos.len() + snap.audios.len());
    let now = now_str();
    // Список читает настройки и сам берёт базу: спросить его надо до того, как она занята здесь,
    // иначе узел замирает навсегда.
    let excluded = crate::media_exclude::list(node);
    let conn = conn_lock(node);
    let items = snap
        .videos
        .iter()
        .map(|i| (i, "video"))
        .chain(snap.audios.iter().map(|i| (i, "audio")))
        .filter(|(i, _)| !crate::media_exclude::is_excluded(&excluded, &i.dir));
    for (item, kind) in items {
        if node
            .media_scan
            .cancel_flag()
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            break;
        }
        let id = format!("lm-{}", &crypto::sha256_hex(item.uri.as_bytes())[..16]);
        let title = if item.name.is_empty() {
            &item.uri
        } else {
            &item.name
        };
        // Теги уже разобраны системой: `tags_done=1`, читать файл по content:// незачем.
        conn.execute(
            "INSERT INTO local_media(id, title, path, kind, size, mtime, created_at, tag_title, artist, album, duration, tags_done, folder)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 1, ?12)
             ON CONFLICT(path) DO UPDATE SET title=?2, kind=?4, size=?5, mtime=?6, tag_title=?8, artist=?9, album=?10, duration=?11, tags_done=1, folder=?12",
            params![id, title, item.uri, kind, item.size as i64, item.mtime, now, item.title, item.artist, item.album, item.duration, item.dir],
        )?;
        node.media_scan.add_indexed();
    }
    Ok(())
}

/// Запускает скан в фоне и сразу отвечает; прогресс — в `/api/media/local/scan/status`.
/// Сколько файлов записывается за один захват базы.
const INDEX_BATCH: usize = 200;

/// Заносит найденные файлы в медиатеку: сведения о файле читаются без блокировки базы, запись — одной
/// транзакцией на порцию.
fn index_scanned_files<K: AsRef<str>>(
    node: &Node,
    files: &[(std::path::PathBuf, K)],
) -> AppResult<()> {
    let now = now_str();
    for batch in files.chunks(INDEX_BATCH) {
        if node
            .media_scan
            .cancel_flag()
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            break;
        }
        let found: Vec<_> = batch
            .iter()
            .filter_map(|(path, kind)| {
                let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
                Some((path, kind.as_ref(), meta))
            })
            .collect();
        let mut conn = conn_lock(node);
        let tx = conn.transaction()?;
        for (path, kind, meta) in &found {
            let path_str = path.to_string_lossy().to_string();
            let id = format!("lm-{}", &crypto::sha256_hex(path_str.as_bytes())[..16]);
            let title = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&path_str)
                .to_string();
            let size = meta.len() as i64;
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            if *kind == "photo" {
                tx.execute(
                    "INSERT OR REPLACE INTO local_photos(path, size, mtime) VALUES(?1, ?2, ?3)",
                    params![path_str, size, mtime],
                )?;
                node.media_scan.add_indexed();
                continue;
            }
            let inserted = tx.execute(
                "INSERT OR IGNORE INTO local_media(id, title, path, kind, size, mtime, created_at) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![id, title, path_str, kind, size, mtime, now],
            )?;
            if inserted == 0 {
                // Пересканирование обновляет только изменившиеся файлы.
                tx.execute(
                    "UPDATE local_media SET title=?2, kind=?3, size=?4, mtime=?5, tags_done=0 WHERE path=?1 AND (mtime<>?5 OR size<>?4 OR title<>?2 OR kind<>?3)",
                    params![path_str, title, kind, size, mtime],
                )?;
            }
            node.media_scan.add_indexed();
        }
        tx.commit()?;
    }
    Ok(())
}

async fn local_media_scan(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    if !node.media_scan.begin() {
        return Ok(Json(json!({ "started": false, "running": true })));
    }
    let worker = Arc::clone(&node);
    tokio::spawn(async move {
        if crate::media_bridge::enabled() {
            // Android: видео и музыка берутся из MediaStore (только чтение), без обхода файловой системы.
            match index_media_store(&worker) {
                Ok(()) => {
                    let cancelled = worker
                        .media_scan
                        .cancel_flag()
                        .load(std::sync::atomic::Ordering::Relaxed);
                    worker.media_scan.finish(false, cancelled);
                }
                Err(e) => worker.media_scan.fail(e.message),
            }
            return;
        }
        let scan_node = Arc::clone(&worker);
        let progress_node = Arc::clone(&scan_node);
        let excluded = crate::media_exclude::list(&worker);
        let scan = tokio::task::spawn_blocking(move || {
            crate::photos::collect_media_files_with(
                200_000,
                scan_node.media_scan.cancel_flag(),
                |n| {
                    progress_node.media_scan.set_found(n);
                },
                &excluded,
            )
        })
        .await;
        let scan = match scan {
            Ok(s) => s,
            Err(e) => {
                worker.media_scan.fail(format!("scan task: {e}"));
                return;
            }
        };
        if scan.cancelled {
            worker.media_scan.finish(scan.truncated, true);
            return;
        }
        worker.media_scan.start_indexing(scan.files.len());
        // Запись в базу — не на потоках веб-сервера и порциями: между порциями база свободна, и программа
        // отвечает, даже когда файлов десятки тысяч.
        let index_node = Arc::clone(&worker);
        let files = scan.files;
        let result = tokio::task::spawn_blocking(move || index_scanned_files(&index_node, &files))
            .await
            .unwrap_or_else(|e| Err(AppError::internal(format!("index task: {e}"))));
        match result {
            Ok(()) => {
                let cancelled = worker
                    .media_scan
                    .cancel_flag()
                    .load(std::sync::atomic::Ordering::Relaxed);
                worker.media_scan.finish(scan.truncated, cancelled);
                crate::media_tags::spawn_backfill(Arc::clone(&worker));
            }
            Err(e) => worker.media_scan.fail(e.message),
        }
    });
    Ok(Json(json!({ "started": true, "running": true })))
}

async fn local_media_scan_status(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let total: i64 = conn_lock(&node).query_row(
        "SELECT (SELECT COUNT(*) FROM local_media) + (SELECT COUNT(*) FROM local_photos)",
        [],
        |r| r.get(0),
    )?;
    Ok(Json(node.media_scan.status(total)))
}

async fn local_media_scan_cancel(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    node.media_scan.request_cancel();
    let total: i64 =
        conn_lock(&node).query_row("SELECT COUNT(*) FROM local_media", [], |r| r.get(0))?;
    Ok(Json(node.media_scan.status(total)))
}

/// Удаляет записи, чьих файлов больше нет на диске.
async fn local_media_cleanup(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    tokio::task::spawn_blocking(move || cleanup_missing_media(&node))
        .await
        .map_err(|e| AppError::internal(format!("cleanup task: {e}")))?
}

/// Диск проверяется без блокировки базы: на тысячах файлов это долго.
fn cleanup_missing_media(node: &Node) -> AppResult<Json<Value>> {
    let (entries, photos): (Vec<(String, String)>, Vec<String>) = {
        let conn = conn_lock(node);
        let mut stmt = conn.prepare("SELECT id, path FROM local_media")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let entries = rows.collect::<Result<Vec<_>, _>>()?;
        let photos = conn
            .prepare("SELECT path FROM local_photos")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        (entries, photos)
    };
    let gone_media: Vec<&String> = entries
        .iter()
        .filter(|(_, path)| {
            if crate::media_bridge::is_content_uri(path) {
                !crate::media_bridge::exists(path)
            } else {
                !std::path::Path::new(path).is_file()
            }
        })
        .map(|(id, _)| id)
        .collect();
    let gone_photos: Vec<&String> = photos
        .iter()
        .filter(|path| !std::path::Path::new(path).is_file())
        .collect();
    let mut removed = 0usize;
    let mut conn = conn_lock(node);
    let tx = conn.transaction()?;
    for id in gone_media {
        removed += tx.execute("DELETE FROM local_media WHERE id=?1", params![id])?;
    }
    for path in gone_photos {
        removed += tx.execute("DELETE FROM local_photos WHERE path=?1", params![path])?;
    }
    tx.commit()?;
    Ok(Json(
        json!({ "checked": entries.len() + photos.len(), "removed": removed }),
    ))
}

async fn local_media_delete(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let conn = conn_lock(&node);
    let removed = conn.execute("DELETE FROM local_media WHERE id=?1", params![id])?;
    if removed == 0 {
        return Err(AppError::not_found("local media not found"));
    }
    Ok(Json(json!({ "deleted": true })))
}

fn local_media_lookup(node: &Node, id: &str) -> AppResult<(String, String)> {
    let conn = conn_lock(node);
    conn.query_row(
        "SELECT title, path FROM local_media WHERE id=?1",
        params![id],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
    )
    .optional()?
    .ok_or_else(|| AppError::not_found("local media not found"))
}

/// Уменьшенная копия от Android (`content://…#thumb`); читается вне потоков веб-сервера.
pub(crate) fn read_thumb(uri: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut file = crate::media_bridge::open(&format!("{uri}#thumb"))?;
    let mut bytes = Vec::new();
    (file.read_to_end(&mut bytes).is_ok() && !bytes.is_empty()).then_some(bytes)
}

/// Обложка из тегов файла (картинка читается из самого файла, на диске отдельно не хранится).
async fn local_media_cover(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
) -> AppResult<Response> {
    let (_, path) = local_media_lookup(&node, &id)?;
    if crate::media_bridge::is_content_uri(&path) {
        // Android: кадр видео готовит сама система (метка `#thumb`), разбирать файл не нужно.
        let data = tokio::task::spawn_blocking(move || read_thumb(&path))
            .await
            .map_err(|e| AppError::internal(format!("cover task: {e}")))?
            .ok_or_else(|| AppError::not_found("no cover"))?;
        let mut out = HeaderMap::new();
        out.insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("image/jpeg"),
        );
        out.insert(
            axum::http::header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("private, max-age=86400"),
        );
        return Ok((out, data).into_response());
    }
    let cover = tokio::task::spawn_blocking(move || {
        crate::media_tags::read(std::path::Path::new(&path), true).and_then(|t| t.cover)
    })
    .await
    .map_err(|e| AppError::internal(format!("cover task: {e}")))?
    .ok_or_else(|| AppError::not_found("no cover"))?;
    let mut out = HeaderMap::new();
    out.insert(axum::http::header::CONTENT_TYPE, header_value(&cover.mime)?);
    out.insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("private, max-age=3600"),
    );
    Ok((out, cover.data).into_response())
}

async fn local_media_stream(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> AppResult<Response> {
    serve_local_media(&node, &id, true, &headers).await
}

async fn local_media_download(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> AppResult<Response> {
    serve_local_media(&node, &id, false, &headers).await
}

/// Значение HTTP-заголовка из строки; ошибка кодировки не должна ронять обработчик.
fn header_value(text: &str) -> AppResult<axum::http::HeaderValue> {
    axum::http::HeaderValue::from_str(text)
        .map_err(|e| AppError::internal(format!("invalid header value: {e}")))
}

fn header_value_or(text: &str, fallback: &'static str) -> axum::http::HeaderValue {
    axum::http::HeaderValue::from_str(text)
        .unwrap_or_else(|_| axum::http::HeaderValue::from_static(fallback))
}

async fn serve_local_media(
    node: &Node,
    id: &str,
    inline: bool,
    headers: &HeaderMap,
) -> AppResult<Response> {
    use tokio::io::{AsyncReadExt, AsyncSeekExt};
    let (name, path) = local_media_lookup(node, id)?;
    let (mut media_file, total) = if crate::media_bridge::is_content_uri(&path) {
        // Android: MediaStore отдаёт файл через дескриптор ContentResolver.
        let std_file = crate::media_bridge::open(&path)
            .ok_or_else(|| AppError::not_found("media file is no longer on disk"))?;
        let file = tokio::fs::File::from_std(std_file);
        let meta = file
            .metadata()
            .await
            .map_err(|_| AppError::not_found("media file is no longer on disk"))?;
        if !meta.is_file() {
            return Err(AppError::not_found("media file is no longer on disk"));
        }
        (file, meta.len())
    } else {
        let meta = tokio::fs::metadata(&path)
            .await
            .map_err(|_| AppError::not_found("media file is no longer on disk"))?;
        if !meta.is_file() {
            return Err(AppError::not_found("media file is no longer on disk"));
        }
        let file = tokio::fs::File::open(&path)
            .await
            .map_err(|_| AppError::not_found("media file is no longer on disk"))?;
        (file, meta.len())
    };
    let range_header = headers
        .get(axum::http::header::RANGE)
        .and_then(|v| v.to_str().ok());
    let mut out_headers = HeaderMap::new();
    let mime = if inline {
        guess_mime(&name)
    } else {
        "application/octet-stream".to_string()
    };
    out_headers.insert(
        axum::http::header::ACCEPT_RANGES,
        axum::http::HeaderValue::from_static("bytes"),
    );
    out_headers.insert(
        axum::http::header::CONTENT_TYPE,
        header_value_or(&mime, "application/octet-stream"),
    );
    out_headers.insert(
        axum::http::header::CONTENT_DISPOSITION,
        header_value(&content_disposition(&name, inline))?,
    );
    let (status, start, end) = match parse_range(range_header, total) {
        RangeResult::Full => (axum::http::StatusCode::OK, 0u64, total.saturating_sub(1)),
        RangeResult::Partial(start, end) => {
            out_headers.insert(
                axum::http::header::CONTENT_RANGE,
                header_value(&format!("bytes {start}-{end}/{total}"))?,
            );
            (axum::http::StatusCode::PARTIAL_CONTENT, start, end)
        }
        RangeResult::Unsatisfiable => {
            out_headers.insert(
                axum::http::header::CONTENT_RANGE,
                header_value(&format!("bytes */{total}"))?,
            );
            return Ok((
                axum::http::StatusCode::RANGE_NOT_SATISFIABLE,
                out_headers,
                Vec::new(),
            )
                .into_response());
        }
    };
    let len = if total == 0 { 0 } else { end - start + 1 };
    out_headers.insert(
        axum::http::header::CONTENT_LENGTH,
        header_value(&len.to_string())?,
    );
    if len == 0 {
        return Ok((status, out_headers, Vec::new()).into_response());
    }
    media_file
        .seek(std::io::SeekFrom::Start(start))
        .await
        .map_err(|e| AppError::internal(format!("seek media: {e}")))?;
    let stream =
        futures_util::stream::unfold((media_file, len), |(mut file, remaining)| async move {
            if remaining == 0 {
                return None;
            }
            let mut buf = vec![0u8; remaining.min(64 * 1024) as usize];
            match file.read(&mut buf).await {
                Ok(0) => None,
                Ok(n) => {
                    buf.truncate(n);
                    Some((
                        Ok::<_, std::io::Error>(axum::body::Bytes::from(buf)),
                        (file, remaining - n as u64),
                    ))
                }
                Err(e) => Some((Err(e), (file, 0))),
            }
        });
    Ok((status, out_headers, axum::body::Body::from_stream(stream)).into_response())
}

fn now_str() -> String {
    crypto::now_rfc3339()
}

// Notes

async fn notes_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let conn = conn_lock(&node);
    let mut stmt = conn.prepare(
        "SELECT note_id, title, body, updated_at, updated_by, last_device_id, last_seq
         FROM notes ORDER BY updated_at DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({
            "note_id": r.get::<_, String>(0)?,
            "title": r.get::<_, String>(1)?,
            "body": r.get::<_, String>(2)?,
            "updated_at": r.get::<_, String>(3)?,
            "updated_by": r.get::<_, String>(4)?,
            "last_device_id": r.get::<_, String>(5)?,
            "last_seq": r.get::<_, i64>(6)?,
        }))
    })?;
    Ok(Json(
        json!({ "notes": rows.collect::<Result<Vec<_>, _>>()? }),
    ))
}

#[derive(Deserialize)]
struct NoteWriteRequest {
    title: String,
    #[serde(default)]
    body: String,
}

async fn notes_create(
    State(node): State<Arc<Node>>,
    Json(body): Json<NoteWriteRequest>,
) -> AppResult<Json<Value>> {
    let note_id = uuid::Uuid::new_v4().to_string();
    let identity = node.identity();
    let event = create_local_event(
        &node,
        "note",
        "upsert",
        &note_id,
        json!({
            "note_id": note_id,
            "title": body.title,
            "body": body.body,
            "updated_at": now_str(),
            "updated_by": identity.name,
        }),
    )?;
    Ok(Json(
        json!({ "note_id": note_id, "event_id": event.event_id }),
    ))
}

async fn note_update(
    State(node): State<Arc<Node>>,
    Path(note_id): Path<String>,
    Json(body): Json<NoteWriteRequest>,
) -> AppResult<Json<Value>> {
    let identity = node.identity();
    let event = create_local_event(
        &node,
        "note",
        "upsert",
        &note_id,
        json!({
            "note_id": note_id,
            "title": body.title,
            "body": body.body,
            "updated_at": now_str(),
            "updated_by": identity.name,
        }),
    )?;
    Ok(Json(
        json!({ "note_id": note_id, "event_id": event.event_id }),
    ))
}

async fn note_delete(
    State(node): State<Arc<Node>>,
    Path(note_id): Path<String>,
) -> AppResult<Json<Value>> {
    let event = create_local_event(&node, "note", "delete", &note_id, json!({}))?;
    Ok(Json(json!({ "deleted": true, "event_id": event.event_id })))
}

async fn note_conflicts(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let conn = conn_lock(&node);
    let mut stmt = conn.prepare(
        "SELECT id, note_id, event_id, incoming_device_id, incoming_title, incoming_body,
                incoming_updated_at, kept_device_id, kept_title, kept_body, kept_updated_at,
                detected_at
         FROM note_conflicts ORDER BY detected_at DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({
            "id": r.get::<_, i64>(0)?,
            "note_id": r.get::<_, String>(1)?,
            "event_id": r.get::<_, String>(2)?,
            "incoming_device_id": r.get::<_, String>(3)?,
            "incoming_title": r.get::<_, String>(4)?,
            "incoming_body": r.get::<_, String>(5)?,
            "incoming_updated_at": r.get::<_, String>(6)?,
            "kept_device_id": r.get::<_, String>(7)?,
            "kept_title": r.get::<_, String>(8)?,
            "kept_body": r.get::<_, String>(9)?,
            "kept_updated_at": r.get::<_, String>(10)?,
            "detected_at": r.get::<_, String>(11)?,
        }))
    })?;
    Ok(Json(
        json!({ "conflicts": rows.collect::<Result<Vec<_>, _>>()? }),
    ))
}

// Tasks

#[derive(Deserialize)]
struct TaskWriteRequest {
    title: String,
    #[serde(default)]
    done: bool,
    #[serde(default)]
    due_date: Option<String>,
    #[serde(default)]
    priority: Option<String>,
    #[serde(default)]
    notes: String,
}

/// Приоритет задачи: `high`, `normal` или `low`; без поля (старый клиент) — обычный.
fn task_priority(value: Option<&str>) -> AppResult<String> {
    match value {
        None => Ok("normal".to_string()),
        Some(v) if matches!(v, "high" | "normal" | "low") => Ok(v.to_string()),
        Some(_) => Err(AppError::bad_request(
            "priority must be high, normal or low",
        )),
    }
}

fn task_payload(task_id: &str, body: &TaskWriteRequest, priority: &str, updated_by: &str) -> Value {
    json!({
        "task_id": task_id,
        "title": body.title,
        "done": body.done,
        "due_date": body.due_date,
        "priority": priority,
        "notes": body.notes,
        "updated_at": now_str(),
        "updated_by": updated_by,
    })
}

async fn tasks_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let conn = conn_lock(&node);
    let mut stmt = conn.prepare(
        "SELECT task_id, title, done, due_date, notes, updated_at, updated_by, priority
         FROM tasks ORDER BY done, updated_at DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({
            "task_id": r.get::<_, String>(0)?,
            "title": r.get::<_, String>(1)?,
            "done": r.get::<_, i64>(2)? != 0,
            "due_date": r.get::<_, Option<String>>(3)?,
            "notes": r.get::<_, String>(4)?,
            "updated_at": r.get::<_, String>(5)?,
            "updated_by": r.get::<_, String>(6)?,
            "priority": r.get::<_, String>(7)?,
        }))
    })?;
    Ok(Json(
        json!({ "tasks": rows.collect::<Result<Vec<_>, _>>()? }),
    ))
}

async fn task_create(
    State(node): State<Arc<Node>>,
    Json(body): Json<TaskWriteRequest>,
) -> AppResult<Json<Value>> {
    let task_id = uuid::Uuid::new_v4().to_string();
    let identity = node.identity();
    let priority = task_priority(body.priority.as_deref())?;
    let payload = task_payload(&task_id, &body, &priority, &identity.name);
    let event = create_local_event(&node, "task", "upsert", &task_id, payload)?;
    Ok(Json(
        json!({ "task_id": task_id, "event_id": event.event_id }),
    ))
}

async fn task_update(
    State(node): State<Arc<Node>>,
    Path(task_id): Path<String>,
    Json(body): Json<TaskWriteRequest>,
) -> AppResult<Json<Value>> {
    let identity = node.identity();
    let priority = task_priority(body.priority.as_deref())?;
    let payload = task_payload(&task_id, &body, &priority, &identity.name);
    let event = create_local_event(&node, "task", "upsert", &task_id, payload)?;
    Ok(Json(
        json!({ "task_id": task_id, "event_id": event.event_id }),
    ))
}

async fn task_delete(
    State(node): State<Arc<Node>>,
    Path(task_id): Path<String>,
) -> AppResult<Json<Value>> {
    let event = create_local_event(&node, "task", "delete", &task_id, json!({}))?;
    Ok(Json(json!({ "deleted": true, "event_id": event.event_id })))
}

// Library

#[derive(Deserialize)]
struct LibraryWriteRequest {
    title: String,
    #[serde(default = "default_library_kind")]
    kind: String,
    #[serde(default = "default_library_status")]
    status: String,
    #[serde(default = "default_library_priority")]
    priority: String,
    #[serde(default)]
    rating: Option<i64>,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    cover_url: Option<String>,
}
fn default_library_kind() -> String {
    "book".to_string()
}
fn default_library_status() -> String {
    "wishlist".to_string()
}
fn default_library_priority() -> String {
    "normal".to_string()
}

fn library_payload(item_id: &str, body: &LibraryWriteRequest, updated_by: &str) -> Value {
    json!({
        "item_id": item_id,
        "title": body.title,
        "kind": body.kind,
        "status": body.status,
        "priority": body.priority,
        "rating": body.rating,
        "notes": body.notes,
        "cover_url": body.cover_url,
        "updated_at": now_str(),
        "updated_by": updated_by,
    })
}

async fn library_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let conn = conn_lock(&node);
    let mut stmt = conn.prepare(
        "SELECT item_id, title, kind, status, priority, rating, notes, cover_url, updated_at, updated_by
         FROM library_items ORDER BY updated_at DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({
            "item_id": r.get::<_, String>(0)?,
            "title": r.get::<_, String>(1)?,
            "kind": r.get::<_, String>(2)?,
            "status": r.get::<_, String>(3)?,
            "priority": r.get::<_, String>(4)?,
            "rating": r.get::<_, Option<i64>>(5)?,
            "notes": r.get::<_, String>(6)?,
            "cover_url": r.get::<_, Option<String>>(7)?,
            "updated_at": r.get::<_, String>(8)?,
            "updated_by": r.get::<_, String>(9)?,
        }))
    })?;
    Ok(Json(
        json!({ "items": rows.collect::<Result<Vec<_>, _>>()? }),
    ))
}

async fn library_create(
    State(node): State<Arc<Node>>,
    Json(body): Json<LibraryWriteRequest>,
) -> AppResult<Json<Value>> {
    let item_id = uuid::Uuid::new_v4().to_string();
    let identity = node.identity();
    let payload = library_payload(&item_id, &body, &identity.name);
    let event = create_local_event(&node, "library", "upsert", &item_id, payload)?;
    Ok(Json(
        json!({ "item_id": item_id, "event_id": event.event_id }),
    ))
}

async fn library_update(
    State(node): State<Arc<Node>>,
    Path(item_id): Path<String>,
    Json(body): Json<LibraryWriteRequest>,
) -> AppResult<Json<Value>> {
    let identity = node.identity();
    let payload = library_payload(&item_id, &body, &identity.name);
    let event = create_local_event(&node, "library", "upsert", &item_id, payload)?;
    Ok(Json(
        json!({ "item_id": item_id, "event_id": event.event_id }),
    ))
}

async fn library_delete(
    State(node): State<Arc<Node>>,
    Path(item_id): Path<String>,
) -> AppResult<Json<Value>> {
    let event = create_local_event(&node, "library", "delete", &item_id, json!({}))?;
    Ok(Json(json!({ "deleted": true, "event_id": event.event_id })))
}

// Chats and messages: см. src/chat.rs

// Files

#[derive(Deserialize)]
struct FileUploadQuery {
    name: String,
    #[serde(default)]
    mime: Option<String>,
    #[serde(default)]
    share: bool,
}

async fn file_upload(
    State(node): State<Arc<Node>>,
    QueryExtractor(query): QueryExtractor<FileUploadQuery>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let _slot = node.dos.try_upload_slot().ok_or_else(|| {
        AppError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "too many concurrent uploads, try again later",
        )
    })?;
    let result = files::store_file(
        &node,
        query.name.trim(),
        query.mime.as_deref().unwrap_or("application/octet-stream"),
        &body,
        query.share,
    )?;
    Ok(Json(json!(result)))
}

#[derive(Deserialize)]
struct FileShareRequest {
    share_mode: String,
}

async fn file_share(
    State(node): State<Arc<Node>>,
    Path(file_id): Path<String>,
    Json(body): Json<FileShareRequest>,
) -> AppResult<Json<Value>> {
    Ok(Json(files::set_share(&node, &file_id, &body.share_mode)?))
}

#[derive(Deserialize)]
struct FilePullRequest {
    peer_device_id: String,
    #[serde(default)]
    max_chunks: Option<u64>,
}

#[derive(Deserialize)]
struct FileSwarmRequest {
    #[serde(default)]
    peer_device_ids: Option<Vec<String>>,
    #[serde(default)]
    max_chunks: Option<u64>,
    #[serde(default)]
    concurrency: Option<usize>,
}

async fn file_swarm_pull(
    State(node): State<Arc<Node>>,
    Path(file_id): Path<String>,
    Json(body): Json<FileSwarmRequest>,
) -> AppResult<Json<Value>> {
    let result = files::swarm_pull_file(
        &node,
        &file_id,
        body.peer_device_ids,
        body.max_chunks,
        body.concurrency.unwrap_or(4),
    )
    .await?;
    Ok(Json(result))
}

async fn file_pull(
    State(node): State<Arc<Node>>,
    Path(file_id): Path<String>,
    Json(body): Json<FilePullRequest>,
) -> AppResult<Json<Value>> {
    let result = files::pull_file(&node, &file_id, &body.peer_device_id, body.max_chunks).await?;
    Ok(Json(result))
}

async fn file_download(
    State(node): State<Arc<Node>>,
    Path(file_id): Path<String>,
    headers: HeaderMap,
) -> AppResult<Response> {
    serve_file(&node, &file_id, false, &headers).await
}

async fn file_stream(
    State(node): State<Arc<Node>>,
    Path(file_id): Path<String>,
    headers: HeaderMap,
) -> AppResult<Response> {
    serve_file(&node, &file_id, true, &headers).await
}

enum RangeResult {
    Full,
    Partial(u64, u64),
    Unsatisfiable,
}

fn parse_range(header: Option<&str>, len: u64) -> RangeResult {
    let Some(h) = header else {
        return RangeResult::Full;
    };
    let Some(spec) = h.trim().strip_prefix("bytes=") else {
        return RangeResult::Full;
    };
    if spec.contains(',') {
        return RangeResult::Full;
    }
    let Some((a, b)) = spec.split_once('-') else {
        return RangeResult::Full;
    };
    if len == 0 {
        return RangeResult::Unsatisfiable;
    }
    let (start, end) = if a.trim().is_empty() {
        let Ok(suffix) = b.trim().parse::<u64>() else {
            return RangeResult::Full;
        };
        if suffix == 0 {
            return RangeResult::Unsatisfiable;
        }
        (len.saturating_sub(suffix), len - 1)
    } else {
        let Ok(start) = a.trim().parse::<u64>() else {
            return RangeResult::Full;
        };
        let end = if b.trim().is_empty() {
            len - 1
        } else {
            match b.trim().parse::<u64>() {
                Ok(e) => e.min(len - 1),
                Err(_) => return RangeResult::Full,
            }
        };
        (start, end)
    };
    if start >= len || start > end {
        return RangeResult::Unsatisfiable;
    }
    RangeResult::Partial(start, end)
}

fn guess_mime(name: &str) -> String {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let mime = match ext.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "ogv" => "video/ogg",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "wmv" => "video/x-ms-wmv",
        "flv" => "video/x-flv",
        "mpg" | "mpeg" => "video/mpeg",
        "ts" => "video/mp2t",
        "3gp" => "video/3gpp",
        "wma" => "audio/x-ms-wma",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "oga" => "audio/ogg",
        "m4a" => "audio/mp4",
        "flac" => "audio/flac",
        "aac" => "audio/aac",
        "opus" => "audio/opus",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        _ => "application/octet-stream",
    };
    mime.to_string()
}

async fn serve_file(
    node: &Node,
    file_id: &str,
    inline: bool,
    headers: &HeaderMap,
) -> AppResult<Response> {
    let (bytes, name, _hash) = files::read_file_bytes(node, file_id)?;
    let total = bytes.len() as u64;
    let range_header = headers
        .get(axum::http::header::RANGE)
        .and_then(|v| v.to_str().ok());
    let mut out_headers = HeaderMap::new();
    let mime = if inline {
        guess_mime(&name)
    } else {
        "application/octet-stream".to_string()
    };
    out_headers.insert(
        axum::http::header::ACCEPT_RANGES,
        axum::http::HeaderValue::from_static("bytes"),
    );
    out_headers.insert(
        axum::http::header::CONTENT_TYPE,
        header_value_or(&mime, "application/octet-stream"),
    );
    out_headers.insert(
        axum::http::header::CONTENT_DISPOSITION,
        header_value(&content_disposition(&name, inline))?,
    );
    match parse_range(range_header, total) {
        RangeResult::Full => {
            out_headers.insert(
                axum::http::header::CONTENT_LENGTH,
                header_value(&total.to_string())?,
            );
            Ok((axum::http::StatusCode::OK, out_headers, bytes).into_response())
        }
        RangeResult::Partial(start, end) => {
            let part = bytes[start as usize..=end as usize].to_vec();
            out_headers.insert(
                axum::http::header::CONTENT_RANGE,
                header_value(&format!("bytes {start}-{end}/{total}"))?,
            );
            out_headers.insert(
                axum::http::header::CONTENT_LENGTH,
                header_value(&part.len().to_string())?,
            );
            Ok((axum::http::StatusCode::PARTIAL_CONTENT, out_headers, part).into_response())
        }
        RangeResult::Unsatisfiable => {
            out_headers.insert(
                axum::http::header::CONTENT_RANGE,
                header_value(&format!("bytes */{total}"))?,
            );
            Ok((
                axum::http::StatusCode::RANGE_NOT_SATISFIABLE,
                out_headers,
                Vec::new(),
            )
                .into_response())
        }
    }
}

fn content_disposition(name: &str, inline: bool) -> String {
    let ascii: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || ".-_".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut encoded = String::new();
    for byte in name.as_bytes() {
        if byte.is_ascii_alphanumeric() || b".-_~".contains(byte) {
            encoded.push(*byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    let kind = if inline { "inline" } else { "attachment" };
    format!("{kind}; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

/// Удаление файла с узла: только своего; ребёнку — ещё и если родитель разрешил удаление
/// (`allow_file_delete`). Проверка тут, а не только в таблице `child_mode`: маршрут удаления файла туда не входит.
async fn file_delete(
    State(node): State<Arc<Node>>,
    Path(file_id): Path<String>,
) -> AppResult<Json<Value>> {
    let owner: String = {
        let conn = conn_lock(&node);
        conn.query_row(
            "SELECT owner_device_id FROM files WHERE file_id=?1",
            params![file_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| AppError::not_found("file not found"))?
    };
    if let Some(policy) = crate::child_mode::child_policy(&node) {
        if !crate::child_mode::gate_open(&policy, crate::child_mode::Gate::FileDelete) {
            crate::child_mode::log_block(&node, "DELETE /api/files", &file_id, "file_delete");
            return Err(crate::child_mode::forbidden(
                "deleting files is closed in the child profile",
            ));
        }
        // Даже с разрешением родителя ребёнок удаляет только свои файлы, не чужие из семейной папки.
        if owner != node.identity().device_id {
            crate::child_mode::log_block(&node, "DELETE /api/files", &file_id, "not_owner");
            return Err(crate::child_mode::forbidden(
                "a child can delete only files of this device",
            ));
        }
    }
    // Чужие файлы семьи доступны только для просмотра и скачивания: удаляет их то устройство, чьи они.
    if owner != node.identity().device_id {
        return Err(crate::child_mode::forbidden(
            "a file can be deleted only on the device that added it",
        ));
    }
    Ok(Json(crate::files::delete_file(&node, &file_id)?))
}

/// Открыть раздел по ярлыку (`dpp ui --open photos|videos|chats`): страница забирает просьбу один раз.
async fn app_open_section_take(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let conn = conn_lock(&node);
    let value: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key='ui_open_section'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(v) = &value {
        conn.execute("DELETE FROM settings WHERE key='ui_open_section'", [])?;
        return Ok(Json(json!({
            "section": crate::desktop::clean_open_section(v),
        })));
    }
    Ok(Json(json!({ "section": null })))
}

async fn app_open_section_set(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let section = body
        .get("section")
        .and_then(Value::as_str)
        .and_then(crate::desktop::clean_open_section)
        .ok_or_else(|| AppError::bad_request("unknown section"))?;
    node.set_setting("ui_open_section", section)?;
    Ok(Json(json!({ "ok": true, "section": section })))
}

async fn files_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let conn = conn_lock(&node);
    let mut stmt = conn.prepare(
        "SELECT f.file_id, f.hash, f.name, f.mime, f.size, f.owner_device_id, f.share_mode,
                f.chunks, f.created_at, f.tags, f.subtitles_url, f.poster_url, f.storage,
                (SELECT COUNT(*) FROM file_chunks fc WHERE fc.hash=f.hash) as local_chunks,
                (SELECT GROUP_CONCAT(fl.device_id, ',') FROM file_locations fl WHERE fl.hash=f.hash AND fl.verified=1) as locations
         FROM files f ORDER BY f.created_at DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({
            "file_id": r.get::<_, String>(0)?,
            "hash": r.get::<_, String>(1)?,
            "name": r.get::<_, String>(2)?,
            "mime": r.get::<_, String>(3)?,
            "size": r.get::<_, i64>(4)?,
            "owner_device_id": r.get::<_, String>(5)?,
            "share_mode": r.get::<_, String>(6)?,
            "chunks": r.get::<_, i64>(7)?,
            "created_at": r.get::<_, String>(8)?,
            "tags": r.get::<_, Option<String>>(9)?,
            "subtitles_url": r.get::<_, Option<String>>(10)?,
            "poster_url": r.get::<_, Option<String>>(11)?,
            "storage": r.get::<_, String>(12)?,
            "local_chunks": r.get::<_, i64>(13)?,
            "locations": r.get::<_, Option<String>>(14)?,
        }))
    })?;
    Ok(Json(
        json!({ "files": rows.collect::<Result<Vec<_>, _>>()? }),
    ))
}

#[derive(Deserialize)]
struct FileMetaRequest {
    #[serde(default)]
    tags: Option<String>,
    #[serde(default)]
    subtitles_url: Option<String>,
    #[serde(default)]
    poster_url: Option<String>,
}

async fn file_meta_set(
    State(node): State<Arc<Node>>,
    Path(file_id): Path<String>,
    Json(body): Json<FileMetaRequest>,
) -> AppResult<Json<Value>> {
    let conn = conn_lock(&node);
    let changed = conn.execute(
        "UPDATE files SET
            tags = COALESCE(?1, tags),
            subtitles_url = COALESCE(?2, subtitles_url),
            poster_url = COALESCE(?3, poster_url)
         WHERE file_id = ?4",
        params![body.tags, body.subtitles_url, body.poster_url, file_id],
    )?;
    if changed == 0 {
        return Err(AppError::not_found("file not found"));
    }
    Ok(Json(json!({ "file_id": file_id, "updated": true })))
}

#[derive(Deserialize)]
struct FilePolicyRequest {
    storage: String,
}

async fn file_policy_set(
    State(node): State<Arc<Node>>,
    Path(file_id): Path<String>,
    Json(body): Json<FilePolicyRequest>,
) -> AppResult<Json<Value>> {
    if body.storage != "keep" && body.storage != "on_demand" {
        return Err(AppError::bad_request("storage must be keep or on_demand"));
    }
    let hash: String = {
        let conn = conn_lock(&node);
        let hash: Option<String> = conn
            .query_row(
                "SELECT hash FROM files WHERE file_id=?1",
                params![file_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(hash) = hash else {
            return Err(AppError::not_found("file not found"));
        };
        conn.execute(
            "UPDATE files SET storage=?1 WHERE file_id=?2",
            params![body.storage, file_id],
        )?;
        hash
    };
    let mut dropped = 0u64;
    if body.storage == "on_demand" {
        dropped = crate::files::drop_local_chunks(&node, &hash)?;
        let conn = conn_lock(&node);
        let identity = node.identity();
        let _ = conn.execute(
            "DELETE FROM file_locations WHERE hash=?1 AND device_id=?2",
            params![hash, identity.device_id],
        );
    }
    Ok(Json(
        json!({ "file_id": file_id, "storage": body.storage, "dropped_chunks": dropped }),
    ))
}

#[derive(Deserialize)]
struct TransferSettingsRequest {
    rate_limit_kbps: u64,
}

async fn transfer_settings_get(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let conn = conn_lock(&node);
    let kbps: u64 = conn
        .query_row(
            "SELECT value FROM settings WHERE key='rate_limit_kbps'",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    Ok(Json(json!({ "rate_limit_kbps": kbps })))
}

async fn transfer_settings_set(
    State(node): State<Arc<Node>>,
    Json(body): Json<TransferSettingsRequest>,
) -> AppResult<Json<Value>> {
    if body.rate_limit_kbps > 10_000_000 {
        return Err(AppError::bad_request("rate_limit_kbps is too large"));
    }
    let conn = conn_lock(&node);
    conn.execute(
        "INSERT INTO settings(key, value) VALUES('rate_limit_kbps', ?1)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![body.rate_limit_kbps.to_string()],
    )?;
    Ok(Json(json!({ "rate_limit_kbps": body.rate_limit_kbps })))
}

async fn tls_status(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    Ok(Json(crate::tls::status(&node)?))
}

async fn tls_set(State(node): State<Arc<Node>>, Json(body): Json<Value>) -> AppResult<Json<Value>> {
    let enabled = body
        .get("enabled")
        .and_then(|v| v.as_bool())
        .ok_or_else(|| AppError::bad_request("enabled must be true or false"))?;
    Ok(Json(crate::tls::set_enabled(&node, enabled)?))
}

async fn location_latest(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let items = crate::location::latest_positions(&node)?;
    Ok(Json(json!({ "items": items })))
}

async fn location_share_get(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    Ok(Json(crate::location::share_status(&node)?))
}

async fn location_share_set(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let enabled = body
        .get("enabled")
        .and_then(|v| v.as_bool())
        .ok_or_else(|| AppError::bad_request("enabled must be true or false"))?;
    let consent = body
        .get("consent")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let guardian_consent = body
        .get("guardian_consent")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    Ok(Json(crate::location::set_share(
        &node,
        enabled,
        consent,
        guardian_consent,
    )?))
}

async fn location_report(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let lat = body
        .get("lat")
        .and_then(|v| v.as_f64())
        .ok_or_else(|| AppError::bad_request("lat is required"))?;
    let lon = body
        .get("lon")
        .and_then(|v| v.as_f64())
        .ok_or_else(|| AppError::bad_request("lon is required"))?;
    let accuracy_m = body.get("accuracy_m").and_then(|v| v.as_f64());
    let recorded_at = body.get("recorded_at").and_then(|v| v.as_i64());
    Ok(Json(crate::location::report(
        &node,
        lat,
        lon,
        accuracy_m,
        recorded_at,
    )?))
}

async fn location_history(
    State(node): State<Arc<Node>>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let device_id = params.get("device_id").cloned().unwrap_or_default();
    let limit = params
        .get("limit")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(200);
    Ok(Json(crate::location::history(&node, &device_id, limit)?))
}

async fn location_places(
    State(node): State<Arc<Node>>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let device_id = params.get("device_id").cloned().unwrap_or_default();
    Ok(Json(crate::location::places(&node, &device_id)?))
}

async fn location_find(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let device_id = body
        .get("device_id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::bad_request("device_id is required"))?;
    Ok(Json(crate::location::find_device(&node, device_id)?))
}

async fn reach_get(State(node): State<Arc<Node>>) -> Json<Value> {
    Json(crate::reach::status(&node))
}

async fn reach_set(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    let Some(on) = body["enabled"].as_bool() else {
        return Err(AppError::bad_request("enabled (boolean) is required"));
    };
    Ok(Json(crate::reach::set_enabled(&node, on).await?))
}

async fn tunnel_get(State(node): State<Arc<Node>>) -> Json<Value> {
    Json(crate::tunnel::status(&node))
}

async fn tunnel_set(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    let (hub, client, hub_contacts) = (
        body["hub"].as_bool(),
        body["client"].as_bool(),
        body["hub_contacts"].as_bool(),
    );
    if hub.is_none() && client.is_none() && hub_contacts.is_none() {
        return Err(AppError::bad_request(
            "hub, client or hub_contacts is required",
        ));
    }
    Ok(Json(
        crate::tunnel::set_enabled(&node, hub, hub_contacts, client).await?,
    ))
}

async fn location_settings_get(State(node): State<Arc<Node>>) -> Json<Value> {
    Json(crate::location::settings(&node))
}

async fn location_settings_put(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let history = body.get("history").and_then(|v| v.as_str());
    let retention = body.get("retention_hours").and_then(|v| v.as_i64());
    if history.is_none() && retention.is_none() {
        return Err(AppError::bad_request(
            "history or retention_hours is required",
        ));
    }
    Ok(Json(crate::location::set_settings(
        &node, history, retention,
    )?))
}

async fn analytics_telemetry_get(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    Ok(Json(crate::analytics::status(&node)?))
}

async fn analytics_telemetry_set(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let on = body
        .get("enabled")
        .and_then(|v| v.as_bool())
        .ok_or_else(|| AppError::bad_request("enabled must be true or false"))?;
    Ok(Json(crate::analytics::set_enabled(&node, on)?))
}

async fn analytics_telemetry_notice(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    Ok(Json(crate::analytics::mark_notice_seen(&node)?))
}

async fn analytics_telemetry_endpoint(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let endpoint = body
        .get("endpoint")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::bad_request("endpoint is required"))?;
    Ok(Json(crate::analytics::set_endpoint(&node, endpoint)?))
}

async fn analytics_telemetry_send(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    Ok(Json(crate::analytics::send_monthly(&node, false).await?))
}

async fn analytics_monthly_ingest(
    State(node): State<Arc<Node>>,
    headers: axum::http::HeaderMap,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let header = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    let geo_country = header("cf-ipcountry").or_else(|| header("x-country-code"));
    let geo_region = header("cf-region-code").or_else(|| header("x-region-code"));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    Ok(Json(crate::analytics::ingest_monthly(
        &node,
        &body,
        geo_country.as_deref(),
        geo_region.as_deref(),
        now,
    )?))
}

fn syshelp_require_adult(node: &Arc<Node>) -> AppResult<()> {
    if crate::location::current_role(node) != "adult" {
        return Err(AppError::forbidden(
            "section is closed in the child profile",
        ));
    }
    Ok(())
}

// «Мой ПК»: разбор дисков и драйверы. Всё только для взрослого: в отчётах имена файлов всего компьютера.
async fn pc_drives(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    Ok(Json(blocking(|| Ok(crate::pcscan::drives())).await?))
}

async fn pc_scan_status(
    State(node): State<Arc<Node>>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    Ok(Json(
        blocking(move || {
            crate::pcscan::refresh_stale(&node.data_dir);
            Ok(crate::pcscan::status(
                &node.data_dir,
                params.get("dir").map(String::as_str),
            ))
        })
        .await?,
    ))
}

async fn pc_scan_start(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    let root = body
        .get("root")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::bad_request("root is required"))?;
    Ok(Json(crate::pcscan::start(node.data_dir.clone(), root)?))
}

async fn pc_scan_cancel(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    crate::pcscan::cancel();
    Ok(Json(json!({ "cancelled": true })))
}

async fn pc_drivers(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    Ok(Json(crate::pcscan::drivers()))
}

async fn pc_drivers_check(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    Ok(Json(crate::pcscan::check_drivers()))
}

async fn pc_windows_update(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    let minimized = crate::winopen::minimized(&node);
    Ok(Json(crate::winopen::run(
        minimized,
        crate::pcscan::open_windows_update,
    )?))
}

/// reg.exe, sc.exe, powershell и обход диска блокируют поток на секунды: такие вызовы идут в пуле
/// блокирующих задач, а не в рабочих потоках tokio.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| AppError::internal(format!("background task failed: {e}")))?
}

async fn syshelp_status(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    Ok(Json(
        blocking(move || crate::syshelp::computer_status(&node, crate::syshelp::real_ops()))
            .await?,
    ))
}

async fn syshelp_catalog(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    let tweaks: Vec<Value> = crate::syshelp::catalog()
        .iter()
        .map(crate::syshelp::tweak_json)
        .collect();
    // Первое определение прав запускает whoami.exe.
    let elevated = blocking(|| {
        Ok(crate::syshelp::SystemOps::is_elevated(
            crate::syshelp::real_ops(),
        ))
    })
    .await?;
    Ok(Json(json!({
        "is_windows": cfg!(windows),
        "system_changes_available": cfg!(windows),
        "elevated": elevated,
        "tweaks": tweaks,
        "package_privacy": crate::syshelp::privacy_package(),
        "note": "применяются только твики из этого каталога; произвольные команды не принимаются",
    })))
}

async fn applog_list(
    State(node): State<Arc<Node>>,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let limit = q.get("limit").and_then(|v| v.parse().ok()).unwrap_or(200);
    let important = q
        .get("important")
        .map(|v| v == "1" || v == "true")
        .unwrap_or(false);
    Ok(Json(crate::applog::list(
        &node,
        limit,
        important,
        q.get("level").map(String::as_str).filter(|v| !v.is_empty()),
        q.get("category")
            .map(String::as_str)
            .filter(|v| !v.is_empty()),
    )?))
}

async fn applog_settings_get(State(node): State<Arc<Node>>) -> Json<Value> {
    Json(crate::applog::settings(&node))
}

async fn applog_settings_put(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    Ok(Json(crate::applog::set_settings(&node, &body)?))
}

/// Паспорт компьютера и набор под него. Первое чтение идёт несколько секунд; `?refresh=1` читает заново.
async fn syshelp_profile(
    State(node): State<Arc<Node>>,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    let refresh = q.contains_key("refresh");
    Ok(Json(
        blocking(move || {
            if refresh {
                crate::syshelp::forget_passport();
            }
            crate::syshelp::sets::profile(&node, crate::syshelp::real_ops())
        })
        .await?,
    ))
}

async fn syshelp_purpose(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let purpose = body
        .get("purpose")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::bad_request("purpose is required"))?;
    Ok(Json(crate::syshelp::sets::set_purpose(&node, purpose)?))
}

/// Что из применённого вернули обратно вне программы. Только чтение.
async fn syshelp_recheck(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    Ok(Json(
        blocking(move || crate::syshelp::recheck(&node, crate::syshelp::real_ops())).await?,
    ))
}

async fn syshelp_journal(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    Ok(Json(crate::syshelp::journal(&node, 200)?))
}

async fn syshelp_settings_get(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    Ok(Json(crate::syshelp::settings(&node)?))
}

async fn syshelp_settings_put(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let threshold = body.get("battery_threshold").and_then(|v| v.as_i64());
    if threshold.is_none() {
        return Err(AppError::bad_request("battery_threshold is required"));
    }
    Ok(Json(crate::syshelp::set_settings(&node, threshold)?))
}

async fn syshelp_tweak_apply(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let id = body
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::bad_request("id must be a tweak id from the catalog"))?
        .to_string();
    if body
        .get("dry_run")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        // Предпросмотр: «было → станет», права, риск; ничего не пишет.
        return Ok(Json(
            blocking(move || crate::syshelp::preview_tweak(&node, crate::syshelp::real_ops(), &id))
                .await?,
        ));
    }
    let confirm = body
        .get("confirm_battery")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let session = body
        .get("session_id")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    Ok(Json(
        blocking(move || {
            crate::syshelp::apply_tweak(
                &node,
                crate::syshelp::real_ops(),
                &id,
                confirm,
                session.as_deref(),
            )
        })
        .await?,
    ))
}

async fn syshelp_tweak_rollback(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let id = body
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::bad_request("id must be a tweak id from the catalog"))?
        .to_string();
    let confirm = body
        .get("confirm_battery")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    Ok(Json(
        blocking(move || {
            crate::syshelp::rollback_tweak(&node, crate::syshelp::real_ops(), &id, confirm)
        })
        .await?,
    ))
}

async fn syshelp_package_apply(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    // `set` — набор под этот компьютер, а не пакет «Меньше рекламы и сбора данных». Состав считает сервер.
    let set = body.get("set").and_then(|v| v.as_bool()).unwrap_or(false);
    if body
        .get("dry_run")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return Ok(Json(
            blocking(move || {
                let ops = crate::syshelp::real_ops();
                if set {
                    crate::syshelp::preview_set(&node, ops)
                } else {
                    crate::syshelp::preview_package(&node, ops)
                }
            })
            .await?,
        ));
    }
    let confirm = body
        .get("confirm_battery")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    // Без `ids` применяется весь пакет (прежние клиенты); с `ids` — только отмеченное. Набор целиком «одной кнопкой»
    // без списка не применяется.
    let ids: Option<Vec<String>> = match body.get("ids") {
        None => None,
        Some(v) => Some(
            serde_json::from_value(v.clone())
                .map_err(|_| AppError::bad_request("ids must be a list of strings"))?,
        ),
    };
    Ok(Json(
        blocking(move || match ids {
            Some(ids) if set => {
                crate::syshelp::apply_set_selected(&node, crate::syshelp::real_ops(), &ids, confirm)
            }
            None if set => Err(AppError::bad_request("ids are required for a set")),
            Some(ids) => crate::syshelp::apply_package_selected(
                &node,
                crate::syshelp::real_ops(),
                &ids,
                confirm,
            ),
            None => crate::syshelp::apply_package(&node, crate::syshelp::real_ops(), confirm),
        })
        .await?,
    ))
}

async fn syshelp_session_rollback(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let session = body
        .get("session_id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::bad_request("session_id is required"))?
        .to_string();
    let confirm = body
        .get("confirm_battery")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    Ok(Json(
        blocking(move || {
            crate::syshelp::rollback_session(&node, crate::syshelp::real_ops(), &session, confirm)
        })
        .await?,
    ))
}

async fn syshelp_disk_scan(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    let force = body.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
    let reading =
        blocking(|| Ok(crate::syshelp::current_power(crate::syshelp::real_ops()))).await?;
    let threshold = crate::syshelp::battery_threshold(&node);
    if !force && !crate::syshelp::background_allowed(&reading, threshold) {
        return Err(AppError::conflict(format!(
            "скан диска не запускается на батарее (порог {threshold}% или изношенная батарея); подключите зарядку или передайте force=true"
        )));
    }
    let root = crate::syshelp::resolve_root(body.get("root").and_then(|v| v.as_str()));
    let scan_root = root.clone();
    let entries =
        blocking(move || crate::syshelp::scan_disk(&scan_root, crate::syshelp::MAX_SCAN_ENTRIES))
            .await?;
    let min_size = body
        .get("min_size")
        .and_then(|v| v.as_u64())
        .unwrap_or(10 * 1024 * 1024);
    let limit = body.get("limit").and_then(|v| v.as_u64()).unwrap_or(50) as usize;
    Ok(Json(json!({
        "root": root.to_string_lossy(),
        "files": entries.len(),
        "largest": crate::syshelp::largest(&entries, limit),
        "duplicates": crate::syshelp::duplicates(&entries, min_size.max(crate::syshelp::MIN_DUP_SIZE), limit),
        "recommendations": crate::syshelp::recommendations(&entries, min_size, limit),
        "note": "только анализ: файлы не удаляются и не переносятся",
    })))
}

async fn syshelp_disk_snapshot(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let force = body.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
    let root = crate::syshelp::resolve_root(body.get("root").and_then(|v| v.as_str()));
    Ok(Json(
        blocking(move || {
            crate::syshelp::snapshot_with_battery_check(
                &node,
                crate::syshelp::real_ops(),
                &root,
                force,
            )
        })
        .await?,
    ))
}

async fn syshelp_disk_changes(
    State(node): State<Arc<Node>>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let root = params.get("root").cloned().unwrap_or_default();
    let period = params.get("period").map(|s| s.as_str()).unwrap_or("week");
    Ok(Json(crate::syshelp::disk_changes(&node, &root, period)?))
}

async fn syshelp_drivers(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    Ok(Json(
        blocking(|| crate::syshelp::driver_recommendations(crate::syshelp::real_ops())).await?,
    ))
}

async fn syshelp_cleanup_scan(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    Ok(Json(
        blocking(|| Ok(crate::syshelp::cleanup::scan())).await?,
    ))
}

/// Удаление по выбранным идентификаторам категорий; пути из запроса не принимаются.
async fn syshelp_cleanup_run(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    let ids: Vec<String> = serde_json::from_value(body["ids"].clone())
        .map_err(|_| AppError::bad_request("ids must be a list of strings"))?;
    let confirm = body["confirm"].as_bool().unwrap_or(false);
    Ok(Json(
        blocking(move || crate::syshelp::cleanup::run(&ids, confirm)).await?,
    ))
}

async fn syshelp_cleanup_progress(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    Ok(Json(crate::syshelp::cleanup::progress()))
}

async fn syshelp_health(
    State(node): State<Arc<Node>>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    let refresh = params.get("refresh").is_some_and(|v| v == "1");
    Ok(Json(
        blocking(move || Ok(crate::syshelp::health::health(refresh))).await?,
    ))
}

async fn syshelp_startup(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    Ok(Json(
        blocking(|| {
            let elevated = crate::syshelp::SystemOps::is_elevated(crate::syshelp::real_ops());
            Ok(crate::syshelp::startup::inventory(elevated))
        })
        .await?,
    ))
}

async fn syshelp_open(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    let target = body["target"]
        .as_str()
        .ok_or_else(|| AppError::bad_request("target is required"))?;
    let target = target.to_string();
    let id = body["id"].as_str().map(str::to_string);
    let minimized = crate::winopen::minimized(&node);
    Ok(Json(
        blocking(move || {
            crate::winopen::run(minimized, || crate::syshelp::open(&target, id.as_deref()))
        })
        .await?,
    ))
}

/// Помощник с правами администратора (волна 5, блок 5): запуск — только по явному действию взрослого (окно UAC,
/// ожидание ответа до минуты), состояние, остановка. В детском профиле — 403.
async fn syshelp_helper_start(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    Ok(Json(
        blocking(move || crate::syshelp::helper::start(&node, crate::syshelp::real_ops())).await?,
    ))
}

async fn syshelp_helper_status(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    Ok(Json(
        blocking(move || crate::syshelp::helper::status(&node, crate::syshelp::real_ops())).await?,
    ))
}

async fn syshelp_helper_stop(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    syshelp_require_adult(&node)?;
    Ok(Json(
        blocking(move || crate::syshelp::helper::stop(&node)).await?,
    ))
}

async fn blacklist_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let items = crate::knocks::list_blacklist(&node)?;
    Ok(Json(
        json!({ "items": items, "max_knock_attempts": crate::knocks::max_attempts(&node) }),
    ))
}

async fn blacklist_add(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let source = body
        .get("source")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::bad_request("source is required"))?;
    let reason = body
        .get("reason")
        .and_then(|v| v.as_str())
        .unwrap_or("manual");
    crate::knocks::blacklist(&node, source, reason)?;
    Ok(Json(
        json!({ "blocked": true, "source": source, "reason": reason }),
    ))
}

async fn blacklist_remove(
    State(node): State<Arc<Node>>,
    axum::extract::Path(source): axum::extract::Path<String>,
) -> AppResult<Json<Value>> {
    let removed = crate::knocks::unblacklist(&node, &source)?;
    Ok(Json(json!({ "removed": removed, "source": source })))
}

async fn knocks_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let limit = 200;
    let items = crate::knocks::list_knocks(&node, limit)?;
    Ok(Json(json!({ "items": items })))
}

async fn knock_record(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let source = body
        .get("source")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::bad_request("source is required"))?;
    let action = body
        .get("action")
        .and_then(|v| v.as_str())
        .unwrap_or("connect");
    Ok(Json(crate::knocks::record_knock(&node, source, action)?))
}

async fn knock_limit_get(State(node): State<Arc<Node>>) -> Json<Value> {
    Json(json!({ "max_knock_attempts": crate::knocks::max_attempts(&node) }))
}

async fn knock_limit_put(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let limit = body
        .get("max_knock_attempts")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| AppError::bad_request("max_knock_attempts is required"))?;
    let saved = crate::knocks::set_max_attempts(&node, limit)?;
    Ok(Json(json!({ "max_knock_attempts": saved })))
}

async fn notifications_rules_get(State(node): State<Arc<Node>>) -> Json<Value> {
    Json(crate::notifications::get_rules(&node))
}

async fn notifications_rules_put(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    Ok(Json(crate::notifications::set_rules(&node, &body)?))
}

async fn notifications_emit(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let kind = body
        .get("kind")
        .and_then(|v| v.as_str())
        .unwrap_or("messages");
    let title = body
        .get("title")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::bad_request("title is required"))?;
    let text = body.get("body").and_then(|v| v.as_str()).unwrap_or("");
    let entity = body.get("entity_id").and_then(|v| v.as_str());
    let delivered = crate::notifications::emit(&node, kind, title, text, entity)?;
    Ok(Json(json!({ "delivered": delivered })))
}

async fn dashboard_layouts_get(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    Ok(Json(crate::notifications::list_layouts(&node)?))
}

async fn dashboard_layouts_put(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    Ok(Json(crate::notifications::save_layout(&node, &body)?))
}

async fn notifications_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let conn = conn_lock(&node);
    let mut stmt = conn.prepare(
        "SELECT notification_id, kind, title, body, entity_id, created_at, read_at, silent
         FROM notifications ORDER BY created_at DESC LIMIT 100",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({
            "notification_id": r.get::<_, String>(0)?,
            "kind": r.get::<_, String>(1)?,
            "title": r.get::<_, String>(2)?,
            "body": r.get::<_, String>(3)?,
            "entity_id": r.get::<_, Option<String>>(4)?,
            "created_at": r.get::<_, String>(5)?,
            "read_at": r.get::<_, Option<String>>(6)?,
            // Сообщение из заглушенного чата: без тоста, звука и бейджа.
            "silent": r.get::<_, i64>(7)? != 0,
        }))
    })?;
    let items = rows.collect::<Result<Vec<_>, _>>()?;
    let unread: i64 = conn.query_row(
        "SELECT COUNT(*) FROM notifications WHERE read_at IS NULL AND silent=0",
        [],
        |r| r.get(0),
    )?;
    Ok(Json(json!({ "notifications": items, "unread": unread })))
}

async fn notification_read(
    State(node): State<Arc<Node>>,
    Path(notification_id): Path<String>,
) -> AppResult<Json<Value>> {
    let conn = conn_lock(&node);
    let changed = conn.execute(
        "UPDATE notifications SET read_at=?1 WHERE notification_id=?2 AND read_at IS NULL",
        params![now_str(), notification_id],
    )?;
    Ok(Json(
        json!({ "notification_id": notification_id, "marked": changed }),
    ))
}

async fn notifications_read_all(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let conn = conn_lock(&node);
    let changed = conn.execute(
        "UPDATE notifications SET read_at=?1 WHERE read_at IS NULL",
        params![now_str()],
    )?;
    Ok(Json(json!({ "marked": changed })))
}

async fn search(
    State(node): State<Arc<Node>>,
    QueryExtractor(q): QueryExtractor<SearchQuery>,
) -> AppResult<Json<Value>> {
    let query_text = q.q.trim().to_string();
    if query_text.is_empty() {
        return Ok(Json(json!({ "results": [] })));
    }
    let mut match_expr = String::new();
    for (i, token) in query_text.split_whitespace().enumerate() {
        let clean: String = token.chars().filter(|c| c.is_alphanumeric()).collect();
        if clean.is_empty() {
            continue;
        }
        if i > 0 && !match_expr.is_empty() {
            match_expr.push_str(" AND ");
        }
        match_expr.push_str(&format!("\"{}\"*", clean.to_lowercase()));
    }
    if match_expr.is_empty() {
        return Ok(Json(json!({ "results": [] })));
    }
    let conn = conn_lock(&node);
    let mut stmt = conn.prepare(
        "SELECT entity_type, entity_id, title, snippet(search_fts, 2, '', '', '…', 12)
         FROM search_fts WHERE search_fts MATCH ?1
           AND NOT (entity_type='message' AND entity_id IN (SELECT message_id FROM chat_hidden_local))
           AND NOT (entity_type='conversation' AND entity_id IN (SELECT conversation_id FROM chat_trashed))
         ORDER BY rank LIMIT 50",
    )?;
    let rows = stmt.query_map(params![match_expr], |r| {
        Ok(json!({
            "entity_type": r.get::<_, String>(0)?,
            "entity_id": r.get::<_, String>(1)?,
            "title": r.get::<_, String>(2)?,
            "snippet": r.get::<_, String>(3)?,
        }))
    })?;
    Ok(Json(
        json!({ "results": rows.collect::<Result<Vec<_>, _>>()? }),
    ))
}

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
}

async fn events_list(
    State(node): State<Arc<Node>>,
    QueryExtractor(q): QueryExtractor<EventsQuery>,
) -> AppResult<Json<Value>> {
    let limit = q.limit.unwrap_or(DEFAULT_EVENT_LIMIT).clamp(1, 500);
    let conn = conn_lock(&node);
    let mut stmt = conn.prepare(&format!(
        "SELECT {EVENT_COLUMNS} FROM events ORDER BY rowid DESC LIMIT ?1"
    ))?;
    let rows = stmt.query_map(params![limit], event_to_json)?;
    Ok(Json(
        json!({ "events": rows.collect::<Result<Vec<_>, _>>()? }),
    ))
}

#[derive(Deserialize)]
struct EventsQuery {
    limit: Option<i64>,
}

fn event_to_json(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    // Вычищенное событие отдаётся с заглушкой, `payload_hash` и `redacted: true`.
    Ok(crate::events::json_event(&event_from_row(row)?))
}

// Backups

fn body_passphrase(body: &Bytes) -> Option<String> {
    let parsed: Value = serde_json::from_slice(body).unwrap_or_else(|_| json!({}));
    parsed
        .get("passphrase")
        .and_then(Value::as_str)
        .map(str::to_string)
}

async fn backups_diagnostics(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    Ok(Json(backup::diagnostics(&node)?))
}

/// Восстановление и перенос запускает только взрослый (решение владельца).
fn require_adult_for_recovery(node: &Arc<Node>) -> AppResult<()> {
    if crate::location::current_role(node) != "adult" {
        return Err(AppError::forbidden(
            "recovery can be started only by an adult",
        ));
    }
    Ok(())
}

async fn backups_repair(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    require_adult_for_recovery(&node)?;
    let result = backup::repair(&node);
    match &result {
        Ok(v) if v["repaired"] == true => crate::applog::important(
            &node,
            "warn",
            "backup",
            "База восстановлена из резервной копии",
            v["restored_from"].as_str().unwrap_or(""),
        ),
        Err(e) => crate::applog::important(
            &node,
            "error",
            "backup",
            "Восстановление не удалось",
            &e.message,
        ),
        _ => {}
    }
    Ok(Json(result?))
}

async fn transfer_guide(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    require_adult_for_recovery(&node)?;
    Ok(Json(backup::transfer_guide(&node)?))
}

async fn backups_create(State(node): State<Arc<Node>>, body: Bytes) -> AppResult<Json<Value>> {
    let passphrase = body_passphrase(&body);
    Ok(Json(backup::create_backup(
        &node,
        "manual",
        passphrase.as_deref(),
    )?))
}

async fn backups_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    Ok(Json(json!({ "backups": backup::list_backups(&node)? })))
}

async fn backup_verify(
    State(node): State<Arc<Node>>,
    Path(backup_id): Path<String>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let passphrase = body_passphrase(&body);
    Ok(Json(backup::verify_backup(
        &node,
        &backup_id,
        passphrase.as_deref(),
    )?))
}

async fn backup_restore(
    State(node): State<Arc<Node>>,
    Path(backup_id): Path<String>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let passphrase = body_passphrase(&body);
    Ok(Json(backup::restore_backup(
        &node,
        &backup_id,
        passphrase.as_deref(),
    )?))
}

// Security: password, optional TOTP two-factor authentication, recovery codes

fn body_json(body: &Bytes) -> Value {
    serde_json::from_slice(body).unwrap_or_else(|_| json!({}))
}

fn body_str(parsed: &Value, key: &str) -> Option<String> {
    parsed.get(key).and_then(Value::as_str).map(str::to_string)
}

fn require_session(node: &Node, headers: &HeaderMap) -> AppResult<String> {
    if let Some(t) = header_str(headers, "x-dpp-token") {
        if crypto::constant_time_eq(t.as_bytes(), node.local_token.as_bytes()) {
            return Ok("token".to_string());
        }
    }
    session_cookie(headers).ok_or_else(|| AppError::unauthorized("session cookie required"))
}

async fn security_status(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let mut status = security::status(&node)?;
    // Заперта ли сессия этого окна (по токену приложения — никогда).
    let locked = match session_cookie(&headers) {
        Some(s) if s != node.local_token => security::session_unlocked(&node, &s)? == Some(false),
        _ => false,
    };
    status["locked"] = json!(locked);
    Ok(Json(status))
}

async fn security_lock(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    security::lock(&node)?;
    Ok(Json(json!({ "locked": true })))
}

async fn security_attempts(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    Ok(Json(
        json!({ "attempts": security::login_attempts_log(&node)? }),
    ))
}

async fn security_unlock(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let session = require_session(&node, &headers)?;
    let parsed = body_json(&body);
    Ok(Json(security::unlock(
        &node,
        &session,
        body_str(&parsed, "password").as_deref(),
        body_str(&parsed, "totp_code").as_deref(),
        body_str(&parsed, "recovery_code").as_deref(),
    )?))
}

async fn security_set_password(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let session = require_session(&node, &headers)?;
    let parsed = body_json(&body);
    let proof = security::Proof {
        password: parsed.get("current_password").and_then(Value::as_str),
        totp_code: parsed.get("totp_code").and_then(Value::as_str),
        recovery_code: parsed.get("recovery_code").and_then(Value::as_str),
    };
    security::set_password(
        &node,
        &session,
        &proof,
        &body_str(&parsed, "new_password").unwrap_or_default(),
    )?;
    Ok(Json(security::status(&node)?))
}

fn with_proof<T>(body: &Bytes, f: impl FnOnce(&security::Proof) -> T) -> T {
    let parsed = body_json(body);
    let text = |key: &str| parsed.get(key).and_then(Value::as_str);
    f(&security::Proof {
        password: text("password"),
        totp_code: text("totp_code"),
        recovery_code: text("recovery_code"),
    })
}

async fn security_confirm(State(node): State<Arc<Node>>, body: Bytes) -> AppResult<Json<Value>> {
    let enabled = body_json(&body)["enabled"]
        .as_bool()
        .ok_or_else(|| AppError::bad_request("enabled must be true or false"))?;
    with_proof(&body, |p| {
        security::set_confirm_dangerous(&node, enabled, p)
    })?;
    Ok(Json(security::status(&node)?))
}

async fn security_disable_password(
    State(node): State<Arc<Node>>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    with_proof(&body, |p| security::disable_password(&node, p))?;
    Ok(Json(security::status(&node)?))
}

async fn security_totp_setup(State(node): State<Arc<Node>>, body: Bytes) -> AppResult<Json<Value>> {
    let parsed = body_json(&body);
    Ok(Json(security::totp_setup(
        &node,
        body_str(&parsed, "password").as_deref(),
    )?))
}

async fn security_totp_enable(
    State(node): State<Arc<Node>>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let parsed = body_json(&body);
    Ok(Json(security::totp_enable(
        &node,
        &body_str(&parsed, "code").unwrap_or_default(),
    )?))
}

async fn security_totp_disable(
    State(node): State<Arc<Node>>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    with_proof(&body, |p| security::totp_disable(&node, p))?;
    Ok(Json(security::status(&node)?))
}

async fn security_recovery_regenerate(
    State(node): State<Arc<Node>>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let mut res = with_proof(&body, |p| security::regenerate_recovery_codes(&node, p))?;
    if let Some(obj) = res.as_object_mut() {
        if let Ok(status) = security::status(&node) {
            if let Some(s) = status.as_object() {
                for (k, v) in s {
                    obj.insert(k.clone(), v.clone());
                }
            }
        }
    }
    Ok(Json(res))
}

// Peer API

/// Сколько устройств одновременно ждут одобрения владельца.
const MAX_PENDING_DEVICES: i64 = 50;

async fn peer_join(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let parsed: Value = serde_json::from_slice(&body)?;
    let device_id = parsed
        .get("device_id")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::bad_request("missing device_id"))?
        .to_string();
    let device_name = parsed
        .get("device_name")
        .and_then(Value::as_str)
        .unwrap_or("device")
        .to_string();
    let public_key = parsed
        .get("public_key")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::bad_request("missing public_key"))?
        .to_string();
    let network_id = parsed
        .get("network_id")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::bad_request("missing network_id"))?
        .to_string();
    let invite_secret = parsed
        .get("invite_secret")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::bad_request("missing invite_secret"))?
        .to_string();
    let listen_url = parsed
        .get("listen_url")
        .and_then(Value::as_str)
        .filter(|u| sync::peer_url_ok(u))
        .unwrap_or("")
        .to_string();
    if device_id.is_empty()
        || device_id.len() > 128
        || device_name.chars().count() > 256
        || public_key.len() > 128
    {
        return Err(AppError::bad_request("join fields are too long"));
    }

    let timestamp = header_str(&headers, sync::HEADER_TIMESTAMP)
        .ok_or_else(|| AppError::unauthorized("missing timestamp header"))?
        .parse::<i64>()
        .map_err(|_| AppError::unauthorized("invalid timestamp"))?;
    let nonce = header_str(&headers, sync::HEADER_NONCE)
        .ok_or_else(|| AppError::unauthorized("missing nonce header"))?;
    let signature = header_str(&headers, sync::HEADER_SIGNATURE)
        .ok_or_else(|| AppError::unauthorized("missing signature header"))?;
    let now = crypto::now_unix();
    if (now - timestamp).abs() > 300 {
        return Err(AppError::unauthorized(
            "join timestamp is outside the allowed window",
        ));
    }
    let signing_input =
        crypto::request_signing_input("POST", "/api/peer/join", timestamp, &nonce, &body);
    if !crypto::verify(&public_key, signing_input.as_bytes(), &signature) {
        return Err(AppError::unauthorized("invalid join signature"));
    }

    let identity = node.identity();
    let Some(current_network_id) = node.network_id() else {
        return Err(AppError::conflict("this node has no network yet"));
    };
    let key_fingerprint = crate::e2ee::network_key(&node)?
        .map(|k| sync::network_key_fingerprint(&k))
        .unwrap_or_default();
    let (existing_network_id, network_name, invite_secret_expected, owner_device_id, owner_pk): (
        String,
        String,
        String,
        String,
        Option<String>,
    ) = {
        let conn = conn_lock(&node);
        let (network_id_db, name_db, secret_db, owner_db): (String, String, String, String) = conn
            .query_row(
                "SELECT network_id, name, invite_secret, owner_device_id FROM networks WHERE network_id=?1",
                params![current_network_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )?;
        let owner_pk = conn
            .query_row(
                "SELECT public_key FROM devices WHERE device_id=?1 AND network_id=?2 AND status='active'",
                params![owner_db, network_id_db],
                |r| r.get(0),
            )
            .optional()?;
        (network_id_db, name_db, secret_db, owner_db, owner_pk)
    };
    if network_id != existing_network_id
        || !crypto::constant_time_eq(invite_secret.as_bytes(), invite_secret_expected.as_bytes())
    {
        return Err(AppError::forbidden("invalid network or invite secret"));
    }
    let expires_at = parsed
        .get("expires_at")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let invite_url = parsed
        .get("invite_url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let invite_signature = parsed
        .get("invite_signature")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if expires_at <= now {
        return Err(AppError::forbidden("invite has expired"));
    }
    let invite = InvitePayload {
        network_id: existing_network_id.clone(),
        network_name: network_name.clone(),
        invite_secret: invite_secret.clone(),
        url: invite_url,
        expires_at,
        invite_signature,
        owner_key: None,
    };
    match owner_pk {
        Some(pk) if sync::verify_invite_signature(&invite, &pk) => {}
        _ => return Err(AppError::forbidden("invite signature is invalid")),
    }
    // Старые версии отпечаток не присылают.
    if parsed
        .get("network_key_sha256")
        .and_then(Value::as_str)
        .is_some_and(|sent| sent != key_fingerprint)
    {
        return Err(AppError::forbidden(
            "invite code was altered: network key does not match",
        ));
    }
    sync::consume_nonce(&node, &nonce, now)?;
    crate::peer_link::forget_tls(&node, &device_id);
    if device_id == owner_device_id || device_id == identity.device_id {
        return Err(AppError::forbidden("invalid device id"));
    }

    {
        let mut conn = node.db.lock().expect("db lock");
        let tx = conn.transaction()?;
        let existing: Option<(String, String)> = tx
            .query_row(
                "SELECT public_key, status FROM devices WHERE device_id=?1",
                params![device_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((existing_key, status)) = existing {
            if existing_key != public_key {
                return Err(AppError::forbidden(
                    "device id is already used with another key",
                ));
            }
            if status == "revoked" {
                return Err(AppError::forbidden(
                    "device was revoked by the network owner",
                ));
            }
            if status == "pending" {
                tx.execute(
                    "UPDATE devices SET address=NULLIF(?2, ''), name=?3 WHERE device_id=?1",
                    params![device_id, listen_url, device_name],
                )?;
                tx.commit()?;
                return Ok(Json(json!({
                    "status": "pending",
                    "network_id": existing_network_id,
                    "name": network_name,
                    "owner_device_id": owner_device_id,
                })));
            }
            tx.execute(
                "UPDATE devices SET address=NULLIF(?2, '') WHERE device_id=?1",
                params![device_id, listen_url],
            )?;
        } else {
            let pending: i64 = tx.query_row(
                "SELECT COUNT(*) FROM devices WHERE status='pending'",
                [],
                |r| r.get(0),
            )?;
            if pending >= MAX_PENDING_DEVICES {
                return Err(AppError::new(
                    axum::http::StatusCode::TOO_MANY_REQUESTS,
                    "too many devices are waiting for approval",
                ));
            }
            tx.execute(
                "INSERT INTO devices(device_id, network_id, name, public_key, status, address, joined_at)
                 VALUES(?1, ?2, ?3, ?4, 'pending', NULLIF(?5, ''), ?6)",
                params![device_id, existing_network_id, device_name, public_key, listen_url, crypto::now_rfc3339()],
            )?;
            tx.commit()?;
            // Уведомление уйдёт, как только освободится блокировка базы.
            let n = Arc::clone(&node);
            let dn = device_name.clone();
            tokio::spawn(async move {
                crate::applog::important(
                    &n,
                    "info",
                    "devices",
                    "Новое устройство просит подключиться",
                    &dn,
                );
                let _ = crate::notifications::emit(
                    &n,
                    "devices",
                    "Запрос на подключение устройства",
                    &dn,
                    None,
                );
            });
            return Ok(Json(json!({
                "status": "pending",
                "network_id": existing_network_id,
                "name": network_name,
                "owner_device_id": owner_device_id,
            })));
        }
        let event = crate::events::create_local_event_tx(
            &node,
            &tx,
            "device",
            "add",
            &device_id,
            json!({
                "device_id": device_id,
                "name": device_name,
                "public_key": public_key,
                "address": listen_url,
                "joined_at": crypto::now_rfc3339(),
            }),
        );
        if let Err(e) = event {
            tx.rollback()?;
            return Err(e);
        }
        tx.commit()?;
    }

    let peers: Vec<PeerInfo> = {
        let conn = conn_lock(&node);
        let mut stmt = conn.prepare(
            "SELECT device_id, name, public_key, COALESCE(address, '') FROM devices
             WHERE network_id=?1 AND status='active' AND device_id<>?2",
        )?;
        let rows = stmt.query_map(params![existing_network_id, device_id], |r| {
            Ok(PeerInfo {
                device_id: r.get(0)?,
                name: r.get(1)?,
                public_key: r.get(2)?,
                address: r.get(3)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let proof = crypto::invite_proof(&invite_secret_expected, &existing_network_id, &device_id);
    let ownership = crate::ownership::bundle(&conn_lock(&node));
    Ok(Json(json!({
        "ownership": ownership,
        "network_id": existing_network_id,
        "name": network_name,
        "owner_device_id": owner_device_id,
        "proof": proof,
        "peers": peers,
    })))
}

fn header_str(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}

async fn peer_keys(
    State(node): State<Arc<Node>>,
    tls: Option<axum::Extension<PeerTls>>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let auth = verify_peer_request(&node, &headers, "POST", "/api/peer/keys", &body)?;
    if !tls.is_some_and(|t| t.0 .0) {
        return Err(AppError::forbidden("family keys are sent only over TLS"));
    }
    let request: Value = serde_json::from_slice(&body)?;
    if request["network_id"].as_str() != Some(auth.network_id.as_str()) {
        return Err(AppError::forbidden("network mismatch"));
    }
    let incoming: Vec<crate::family_keys::Entry> = serde_json::from_value(request["keys"].clone())?;
    if request.get("ownership").is_some() {
        let ownership: crate::ownership::Bundle =
            serde_json::from_value(request["ownership"].clone())?;
        crate::ownership::merge(&node, &ownership)?;
        crate::ownership::note_capable(&node, &auth.device_id);
    }
    crate::family_keys::merge(&node, &incoming)?;
    let conn = conn_lock(&node);
    // Связка могла только что сообщить, что сам спрашивающий отозван.
    if crate::family_keys::is_revoked(&conn, &auth.device_id) {
        return Err(AppError::forbidden("device access has been revoked"));
    }
    Ok(Json(json!({
        "keys": crate::family_keys::load(&conn),
        "ownership": crate::ownership::bundle(&conn),
    })))
}

/// Пришёл ли запрос peer API по TLS.
#[derive(Clone, Copy)]
pub(crate) struct PeerTls(pub(crate) bool);

/// Устройству, уже работавшему по TLS, простой HTTP запрещён; успешный запрос семьи по TLS ставит эту метку.
async fn peer_tls_guard(
    State(node): State<Arc<Node>>,
    mut req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let tls = req
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .is_some_and(|c| node.tls_conns.lock().is_ok_and(|s| s.contains(&c.0)));
    let device = header_str(req.headers(), sync::HEADER_DEVICE);
    let path = req.uri().path().to_string();
    let family = path.starts_with("/api/peer/sync/")
        || path.starts_with("/api/peer/files/")
        || path.starts_with("/api/peer/attachments/")
        || path.starts_with("/api/peer/iptv/")
        || path.starts_with(crate::remote::PEER_PREFIX)
        || path.starts_with(crate::screen_share::PEER_PREFIX)
        || path.starts_with(crate::explorer::PEER_PREFIX)
        || matches!(
            path.as_str(),
            "/api/peer/keys" | "/api/peer/tunnel/poll" | "/api/peer/tunnel/reply"
        );
    if let Some(id) = device.as_deref() {
        if family && !tls && crate::peer_link::tls_required(&node, id) {
            return AppError::forbidden("this device must connect over TLS").into_response();
        }
    }
    req.extensions_mut().insert(PeerTls(tls));
    let response = next.run(req).await;
    if let Some(id) = device.as_deref() {
        if family && tls && response.status().is_success() {
            crate::peer_link::require_tls(&node, id);
        }
    }
    response
}

async fn peer_pull(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let auth = verify_peer_request(&node, &headers, "POST", "/api/peer/sync/pull", &body)?;
    let request: PullRequest = serde_json::from_slice(&body)?;
    if request.network_id != auth.network_id {
        return Err(AppError::forbidden("network mismatch"));
    }
    // Связь есть, даже если до устройства не достучаться (CGNAT): оно само тянет данные (карта сети).
    let has_listen_url = crate::sync::peer_url_ok(&request.listen_url);
    crate::sync::note_inbound(&node, &auth.device_id, has_listen_url);
    if has_listen_url {
        let conn = conn_lock(&node);
        conn.execute(
            "UPDATE devices SET address=?2 WHERE device_id=?1",
            params![auth.device_id, request.listen_url],
        )?;
    }
    let (events, more, have, peers, full) = {
        let conn = conn_lock(&node);
        let redacted_ok = request
            .caps
            .iter()
            .any(|c| c == crate::events::CAP_REDACTED);
        let (events, more) = missing_events_for_pull(
            &conn,
            &auth.network_id,
            &request.have,
            request.limit.clamp(1, 1000),
            redacted_ok,
        )?;
        let have = state_vector(&conn)?;
        let mut stmt = conn.prepare(
            "SELECT device_id, name, public_key, COALESCE(address, '') FROM devices
             WHERE network_id=?1 AND status='active' AND device_id<>?2",
        )?;
        let peer_rows = stmt.query_map(params![auth.network_id, auth.device_id], |r| {
            Ok(PeerInfo {
                device_id: r.get(0)?,
                name: r.get(1)?,
                public_key: r.get(2)?,
                address: r.get(3)?,
            })
        })?;
        let peers = peer_rows.collect::<Result<Vec<_>, _>>()?;
        drop(stmt);
        // Исходные события вместо заглушек, которые запрашивающий не может подтвердить (см. events.rs).
        let full = crate::events::originals_for(&conn, &auth.network_id, &request.want)?;
        (events, more, have, peers, full)
    };
    let mut out = json!({
        "events": events.iter().map(crate::events::json_event).collect::<Vec<_>>(),
        "more": more,
        "have": have,
        "peers": peers,
        "caps": [crate::events::CAP_REDACTED],
    });
    if !full.is_empty() {
        out["full"] = json!(full
            .iter()
            .map(crate::events::json_event)
            .collect::<Vec<_>>());
    }
    Ok(Json(out))
}

async fn peer_push(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let auth = verify_peer_request(&node, &headers, "POST", "/api/peer/sync/push", &body)?;
    let request: PushRequest = serde_json::from_slice(&body)?;
    if request.network_id != auth.network_id {
        return Err(AppError::forbidden("network mismatch"));
    }
    crate::sync::note_inbound(&node, &auth.device_id, false);
    let mut accepted = 0u64;
    let mut duplicates = 0u64;
    let mut errors = Vec::new();
    let mut cleanup_hashes: Vec<String> = Vec::new();
    for event in &request.events {
        if event.device_id != auth.device_id {
            errors.push(format!(
                "event {} origin does not match caller",
                event.event_id
            ));
            break;
        }
        if event.network_id != auth.network_id {
            errors.push(format!(
                "event {} belongs to another network",
                event.event_id
            ));
            break;
        }
        let mut conn = node.db.lock().expect("db lock");
        let tx = match conn.transaction() {
            Ok(tx) => tx,
            Err(e) => {
                errors.push(e.to_string());
                break;
            }
        };
        let local_device_id = node.identity().device_id;
        let key: Option<String> = tx
            .query_row(
                "SELECT value FROM settings WHERE key='network_key'",
                [],
                |r| r.get(0),
            )
            .optional()
            .unwrap_or(None);
        // Хэш удаляемого файла — до применения события: после удаления записи его не найти, а куски на диске
        // надо убрать, если на содержимое больше никто не ссылается.
        let deleted_file_hash: Option<String> =
            if event.entity_type == "file" && event.op == "delete" {
                tx.query_row(
                    "SELECT hash FROM files WHERE file_id=?1",
                    params![event.entity_id],
                    |r| r.get(0),
                )
                .optional()
                .unwrap_or(None)
            } else {
                None
            };
        match crate::events::apply_remote_event_tx(&tx, event, &local_device_id, key.as_deref()) {
            Ok(accepted_event) => {
                if let Err(commit_err) = tx.commit() {
                    errors.push(commit_err.to_string());
                    break;
                }
                // Уборка кусков — после конца итерации, когда блокировка базы уже отпущена.
                if let Some(hash) = deleted_file_hash {
                    cleanup_hashes.push(hash);
                }
                match accepted_event {
                    crate::events::ApplyOutcome::Applied => accepted += 1,
                    crate::events::ApplyOutcome::Duplicate => duplicates += 1,
                }
            }
            Err(e) => {
                let _ = tx.rollback();
                errors.push(format!("{}: {}", event.event_id, e.message));
                break;
            }
        }
    }
    // Куски удалённых файлов убираем без блокировки базы (cleanup сам её берёт).
    for hash in cleanup_hashes {
        let _ = crate::files::cleanup_orphan_chunks(&node, &hash);
    }
    crate::chat::flush_redactions(&node);
    Ok(Json(
        json!({ "accepted": accepted, "duplicates": duplicates, "errors": errors }),
    ))
}

async fn peer_file_chunk(
    State(node): State<Arc<Node>>,
    Path((file_id, idx)): Path<(String, u64)>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let auth = verify_peer_request(
        &node,
        &headers,
        "GET",
        &format!("/api/peer/files/{file_id}/chunks/{idx}"),
        &[],
    )?;
    let hash = {
        let conn = conn_lock(&node);
        let row: Option<(String, String)> = conn
            .query_row(
                "SELECT hash, share_mode FROM files WHERE file_id=?1",
                params![file_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((hash, share_mode)) = row else {
            return Err(AppError::not_found("file not found"));
        };
        if share_mode != "network_read" {
            return Err(AppError::forbidden("file is not shared with the network"));
        }
        hash
    };
    {
        let conn = conn_lock(&node);
        access::require_grant(&conn, &auth.network_id, &auth.device_id, "disks", "read")?;
    }
    let bytes = files::local_chunk(&node, &hash, idx)?;
    Ok((
        [(
            axum::http::header::CONTENT_TYPE,
            "application/octet-stream".to_string(),
        )],
        bytes,
    )
        .into_response())
}

#[derive(Deserialize)]
struct AttachmentUploadQuery {
    kind: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    duration: Option<i64>,
}

/// Содержимое вложения перед отправкой сообщения в чат `id`.
async fn chat_attachment_upload(
    State(node): State<Arc<Node>>,
    Path(conversation_id): Path<String>,
    QueryExtractor(query): QueryExtractor<AttachmentUploadQuery>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let _slot = node.dos.try_upload_slot().ok_or_else(|| {
        AppError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "too many concurrent uploads, try again later",
        )
    })?;
    let exists = conn_lock(&node)
        .query_row(
            "SELECT 1 FROM conversations WHERE conversation_id=?1 AND deleted_at IS NULL",
            params![conversation_id],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
        .is_some();
    if !exists {
        return Err(AppError::not_found("chat not found").with_code("chat_not_found"));
    }
    Ok(Json(crate::attachments::upload(
        &node,
        &query.kind,
        &query.name,
        query.duration,
        &body,
    )?))
}

#[derive(Deserialize)]
struct AttachmentDownloadQuery {
    #[serde(default)]
    dl: Option<u8>,
}

/// Вложение, лежащее на этом устройстве. Тип определяется по содержимому: показываются только картинки и звук,
/// остальное всегда отдаётся на сохранение.
async fn attachment_download(
    State(node): State<Arc<Node>>,
    Path(hash): Path<String>,
    QueryExtractor(query): QueryExtractor<AttachmentDownloadQuery>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let (kind, meta) = crate::attachments::referenced(&node, &hash)?;
    let bytes = crate::attachments::read(&node, &hash, meta.size.unwrap_or(0).max(0) as u64)?;
    let head = &bytes[..bytes.len().min(16)];
    let shown = match kind.as_str() {
        "photo" => crate::attachments::sniff_image(head),
        "voice" => crate::attachments::sniff_audio(head),
        _ => None,
    };
    let inline = shown.is_some() && query.dl.is_none();
    let name = crate::attachments::clean_name(meta.name.as_deref().unwrap_or("file"));
    let len = bytes.len() as u64;
    let range = headers
        .get(axum::http::header::RANGE)
        .and_then(|v| v.to_str().ok());
    let (status, start, end) = match parse_range(range, len) {
        RangeResult::Full => (axum::http::StatusCode::OK, 0, len.saturating_sub(1)),
        RangeResult::Partial(a, b) => (axum::http::StatusCode::PARTIAL_CONTENT, a, b),
        RangeResult::Unsatisfiable => {
            return Ok((
                axum::http::StatusCode::RANGE_NOT_SATISFIABLE,
                [(axum::http::header::CONTENT_RANGE, format!("bytes */{len}"))],
            )
                .into_response())
        }
    };
    let mut res = (
        status,
        [
            (
                axum::http::header::CONTENT_TYPE,
                shown.unwrap_or("application/octet-stream").to_string(),
            ),
            (
                axum::http::header::CONTENT_DISPOSITION,
                content_disposition(&name, inline),
            ),
            (axum::http::header::ACCEPT_RANGES, "bytes".to_string()),
        ],
        bytes[start as usize..=end as usize].to_vec(),
    )
        .into_response();
    if status == axum::http::StatusCode::PARTIAL_CONTENT {
        if let Ok(value) = format!("bytes {start}-{end}/{len}").parse() {
            res.headers_mut()
                .insert(axum::http::header::CONTENT_RANGE, value);
        }
    }
    Ok(res)
}

async fn attachment_fetch(
    State(node): State<Arc<Node>>,
    Path(hash): Path<String>,
) -> AppResult<Json<Value>> {
    Ok(Json(crate::attachments::fetch(&node, &hash).await?))
}

/// Кусок вложения для другого устройства своей семьи: только из живого сообщения.
async fn peer_attachment_chunk(
    State(node): State<Arc<Node>>,
    Path((hash, idx)): Path<(String, u64)>,
    headers: HeaderMap,
) -> AppResult<Response> {
    verify_peer_request(
        &node,
        &headers,
        "GET",
        &format!("/api/peer/attachments/{hash}/chunks/{idx}"),
        &[],
    )?;
    let sent = conn_lock(&node)
        .query_row(
            "SELECT 1 FROM messages WHERE attachment_hash=?1 AND deleted_at IS NULL LIMIT 1",
            params![hash],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
        .is_some();
    if !sent {
        return Err(AppError::not_found("attachment not found"));
    }
    let bytes = files::local_chunk(&node, &hash, idx)?;
    Ok((
        [(
            axum::http::header::CONTENT_TYPE,
            "application/octet-stream".to_string(),
        )],
        bytes,
    )
        .into_response())
}

// Access model: local aliases, group membership and cross-family grants.

#[derive(Deserialize)]
struct AliasRequest {
    device_id: String,
    alias: String,
}

async fn aliases_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let identity = node.identity();
    let conn = conn_lock(&node);
    let items: Vec<Value> = access::list_aliases(&conn, &identity.device_id)?
        .into_iter()
        .map(|(device_id, alias)| json!({ "device_id": device_id, "alias": alias }))
        .collect();
    Ok(Json(json!({ "aliases": items })))
}

async fn alias_set(
    State(node): State<Arc<Node>>,
    Json(body): Json<AliasRequest>,
) -> AppResult<Json<Value>> {
    let identity = node.identity();
    let alias = body.alias.trim().to_string();
    if alias.chars().count() > 80 {
        return Err(AppError::bad_request("alias is too long"));
    }
    let conn = conn_lock(&node);
    access::set_alias(&conn, &identity.device_id, &body.device_id, &alias)?;
    Ok(Json(json!({ "device_id": body.device_id, "alias": alias })))
}

#[derive(Deserialize)]
struct GrantRequest {
    grantee_device: Option<String>,
    grantee_group: Option<String>,
    scope: String,
    #[serde(default)]
    perms: Option<String>,
    #[serde(default)]
    expires_at: Option<String>,
}

fn default_perms(scope: &str) -> &'static str {
    match scope {
        "messenger" => "send,read",
        "media" => "read",
        "disks" => "list,read",
        "remote_control" => "control",
        _ => "read",
    }
}

async fn grants_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let (network_id, _, _) = require_network(&node)?;
    let conn = conn_lock(&node);
    Ok(Json(
        json!({ "grants": access::list_grants(&conn, &network_id)? }),
    ))
}

async fn grant_create_route(
    State(node): State<Arc<Node>>,
    Json(body): Json<GrantRequest>,
) -> AppResult<Json<Value>> {
    let (network_id, _, owner_device_id) = require_network(&node)?;
    let identity = node.identity();
    if identity.device_id != owner_device_id {
        return Err(AppError::forbidden("only the group owner can grant access"));
    }
    let perms = body
        .perms
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| default_perms(&body.scope))
        .to_string();
    let conn = conn_lock(&node);
    let created = access::create_grant(
        &conn,
        &network_id,
        &identity.device_id,
        body.grantee_device.as_deref(),
        body.grantee_group.as_deref(),
        &body.scope,
        &perms,
        body.expires_at.as_deref(),
    )?;
    Ok(Json(created))
}

async fn grant_revoke_route(
    State(node): State<Arc<Node>>,
    Path(grant_id): Path<String>,
) -> AppResult<Json<Value>> {
    let identity = node.identity();
    let conn = conn_lock(&node);
    access::revoke_grant(&conn, &grant_id, &identity.device_id)?;
    Ok(Json(json!({ "revoked": true, "grant_id": grant_id })))
}

// WebRTC call signaling over the synchronized event log.

#[derive(Deserialize)]
struct CallSignalRequest {
    to_device: String,
    #[serde(default)]
    call_id: Option<String>,
    kind: String,
    #[serde(default)]
    data: Value,
}

fn valid_call_kind(kind: &str) -> bool {
    matches!(
        kind,
        "ring" | "offer" | "answer" | "ice" | "hangup" | "decline" | "busy"
    )
}

async fn call_signal(
    State(node): State<Arc<Node>>,
    Json(body): Json<CallSignalRequest>,
) -> AppResult<Json<Value>> {
    if !valid_call_kind(&body.kind) {
        return Err(AppError::bad_request("unknown call signal kind"));
    }
    let identity = node.identity();
    if body.to_device == identity.device_id {
        return Err(AppError::bad_request("cannot call this node itself"));
    }
    {
        let conn = conn_lock(&node);
        let known: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM devices WHERE device_id=?1 AND status='active'",
                params![body.to_device],
                |r| r.get(0),
            )
            .optional()?;
        if known.is_none() {
            return Err(AppError::not_found(
                "target device is not an active member of the group",
            ));
        }
    }
    let call_id = body
        .call_id
        .filter(|c| !c.trim().is_empty())
        .unwrap_or_else(|| format!("call_{}", crypto::random_token()));
    let payload = json!({
        "to_device": body.to_device,
        "data": body.data,
    });
    let event = crate::events::create_local_event(&node, "call", &body.kind, &call_id, payload)?;
    let _ = event;
    Ok(Json(json!({ "call_id": call_id, "kind": body.kind })))
}

async fn call_signals(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let identity = node.identity();
    let conn = conn_lock(&node);
    let rows: Vec<Value> = {
        let mut stmt = conn.prepare(
            "SELECT signal_id, call_id, from_device, to_device, kind, data, created_at FROM call_signals \
             WHERE from_device=?1 OR to_device=?1 ORDER BY created_at DESC LIMIT 200",
        )?;
        let mapped = stmt.query_map(params![identity.device_id], |r| {
            Ok(json!({
                "signal_id": r.get::<_, String>(0)?,
                "call_id": r.get::<_, String>(1)?,
                "from_device": r.get::<_, String>(2)?,
                "to_device": r.get::<_, String>(3)?,
                "kind": r.get::<_, String>(4)?,
                "data": serde_json::from_str::<Value>(&r.get::<_, String>(5)?).unwrap_or(Value::Null),
                "created_at": r.get::<_, String>(6)?,
            }))
        })?;
        mapped.collect::<Result<Vec<_>, _>>()?
    };
    Ok(Json(json!({ "signals": rows })))
}

#[cfg(test)]
mod transport_tests {
    use super::*;

    #[test]
    fn classifies_lan_ygg_onion_and_remote() {
        assert_eq!(classify_host("192.168.0.10"), "lan");
        assert_eq!(classify_host("localhost"), "lan");
        assert_eq!(classify_host("mypc.local"), "lan");
        assert_eq!(classify_host("200::5"), "ygg");
        assert_eq!(classify_host("[200:dead::1]"), "ygg");
        assert_eq!(classify_host("3ff:abcd::1"), "ygg");
        assert_eq!(classify_host("abc123def456.onion"), "onion");
        assert_eq!(classify_host("93.184.216.34"), "remote");
        assert_eq!(classify_host("example.com"), "remote");
        assert_eq!(classify_host("::1"), "lan");
    }

    #[test]
    fn capabilities_for_narrow_transports_exclude_streaming() {
        assert_eq!(
            device_capabilities("ygg", false),
            json!(["messaging", "file_transfer"])
        );
        assert_eq!(
            device_capabilities("onion", false),
            json!(["messaging", "file_transfer"])
        );
        assert_eq!(
            device_capabilities("lan", true).as_array().unwrap().len(),
            4
        );
    }

    #[test]
    fn elevated_firewall_takes_only_known_rules_and_own_ports() {
        let request = |v: Value| serde_json::from_value::<FirewallHelperRequest>(v);
        for bad in [
            json!({"rule": "lan", "command": "calc"}),
            json!({"rule": "lan", "port": 1}),
            json!({}),
        ] {
            assert!(request(bad.clone()).is_err(), "{bad}");
        }
        let build = |v: Value| elevated_firewall_command(&request(v).unwrap(), 4000, None);
        for bad in ["everything", "lan; calc", "LAN", ""] {
            assert!(build(json!({ "rule": bad })).is_err(), "{bad}");
        }
        let dport = crate::discovery::DISCOVERY_PORT;
        assert_eq!(
            build(json!({"rule": "lan"})).unwrap(),
            lan_firewall_command(4000, dport, None)
        );
        assert_eq!(
            build(json!({"rule": "external"})).unwrap(),
            external_firewall_command(4000, None)
        );
        assert_eq!(
            build(json!({"rule": "external", "enabled": false})).unwrap(),
            remove_external_firewall_command(4000)
        );
    }

    #[test]
    fn elevated_firewall_claims_success_only_for_exit_code_zero() {
        use crate::firewall_elevate::Outcome;
        assert_eq!(elevated_firewall_answer(Outcome::Done)["ok"], true);
        for outcome in [
            Outcome::Cancelled,
            Outcome::Failed(1),
            Outcome::TimedOut,
            Outcome::NotStarted("x".into()),
        ] {
            assert_eq!(
                elevated_firewall_answer(outcome.clone())["ok"],
                false,
                "{outcome:?}"
            );
        }
    }

    #[test]
    fn firewall_command_is_powershell_and_escapes_path() {
        let cmd =
            lan_firewall_command(4000, 43100, Some(r"C:\Program Files\MultiStation\it's.exe"));
        assert!(cmd.contains("New-NetFirewallRule"), "{cmd}");
        assert!(cmd.contains("-LocalPort 4000"), "{cmd}");
        assert!(cmd.contains("-LocalPort 43100"), "{cmd}");
        assert!(cmd.contains("-Profile Private,Domain"), "{cmd}");
        assert!(
            cmd.contains("-Program 'C:\\Program Files\\MultiStation\\it''s.exe'"),
            "{cmd}"
        );
        assert!(!cmd.contains(" & "), "{cmd}");
        assert!(!cmd.contains("netsh"), "{cmd}");
        // Оба правила: только локальная подсеть, прежние правила с тем же именем удаляются перед созданием.
        assert_eq!(
            cmd.matches("-RemoteAddress LocalSubnet").count(),
            2,
            "{cmd}"
        );
        assert!(cmd.contains("Remove-NetFirewallRule -DisplayName 'MultiStation LAN TCP 4000' -ErrorAction SilentlyContinue; New-NetFirewallRule -DisplayName 'MultiStation LAN TCP 4000'"), "{cmd}");
        assert!(cmd.contains("Remove-NetFirewallRule -DisplayName 'MultiStation Discovery UDP 43100' -ErrorAction SilentlyContinue; New-NetFirewallRule -DisplayName 'MultiStation Discovery UDP 43100'"), "{cmd}");
        assert!(
            cmd.find("Remove-NetFirewallRule").unwrap() < cmd.find("New-NetFirewallRule").unwrap()
        );
    }

    /// Разбор строки в одинарных кавычках так, как это делает токенизатор PowerShell: кавычкой считается любой
    /// из `'`, U+2018–U+201B; две кавычки подряд дают вторую из них, одиночная закрывает строку.
    fn ps_unquote(s: &str) -> Option<(String, &str)> {
        let mut it = s.char_indices().peekable();
        let (_, first) = it.next()?;
        if !PS_SINGLE_QUOTES.contains(&first) {
            return None;
        }
        let mut out = String::new();
        while let Some((i, c)) = it.next() {
            if PS_SINGLE_QUOTES.contains(&c) {
                match it.peek() {
                    Some(&(_, n)) if PS_SINGLE_QUOTES.contains(&n) => {
                        it.next();
                        out.push(n);
                    }
                    _ => return Some((out, &s[i + c.len_utf8()..])),
                }
            } else {
                out.push(c);
            }
        }
        None
    }

    #[test]
    fn firewall_program_path_survives_every_powershell_quote() {
        for path in [
            r"C:\Users\O’Brien\dpp.exe",
            r"C:\Users\O'Brien\dpp.exe",
            "C:\\Users\\a\u{2018}b\u{201A}c\u{201B}d\\dpp.exe",
            r"C:\Users\'’x\$env:USERPROFILE`n\dpp.exe",
            r#"C:\Users\“q”\dpp.exe"#,
        ] {
            let quoted = ps_single_quoted(path);
            let (back, rest) = ps_unquote(&quoted).expect("строка закрыта");
            assert_eq!(back, path, "{quoted}");
            assert!(
                rest.is_empty(),
                "кавычка в пути не закрывает строку раньше: {quoted}"
            );
            let cmd = lan_firewall_command(4000, 43100, Some(path));
            assert_eq!(
                cmd.matches(&format!("-Program {quoted}")).count(),
                2,
                "{cmd}"
            );
        }
        assert_eq!(
            ps_single_quoted(r"C:\Users\O’Brien\dpp.exe"),
            r"'C:\Users\O’’Brien\dpp.exe'"
        );
        assert_eq!(
            ps_single_quoted(r"C:\Users\O'Brien\dpp.exe"),
            r"'C:\Users\O''Brien\dpp.exe'"
        );
    }

    /// Вырезает из команды комментарий `<# … #>` (PowerShell его не исполняет) и возвращает исполняемую часть.
    fn ps_strip_block_comments(cmd: &str) -> String {
        let mut out = String::new();
        let mut rest = cmd;
        while let Some(start) = rest.find("<#") {
            out.push_str(&rest[..start]);
            let end = rest[start..].find("#>").expect("комментарий закрыт") + start + 2;
            rest = &rest[end..];
        }
        out.push_str(rest);
        out
    }

    #[test]
    fn external_firewall_command_opens_only_peer_tcp_to_any_address() {
        let path = r"C:\Program Files\MultiStation\it’s.exe";
        let cmd = external_firewall_command(4000, Some(path));
        assert!(
            cmd.trim_start().starts_with("<#"),
            "команда начинается с пояснения: {cmd}"
        );
        let code = ps_strip_block_comments(&cmd);
        assert!(
            !code.contains('#'),
            "в исполняемой части нет комментариев: {code}"
        );
        // Одно правило: прежнее удаляется перед созданием, только TCP peer-порт, без LocalSubnet, с Public.
        assert_eq!(code.matches("New-NetFirewallRule").count(), 1, "{code}");
        assert!(code.contains("Remove-NetFirewallRule -DisplayName 'MultiStation external TCP 4000' -ErrorAction SilentlyContinue; New-NetFirewallRule -DisplayName 'MultiStation external TCP 4000'"), "{code}");
        assert!(
            code.find("Remove-NetFirewallRule").unwrap()
                < code.find("New-NetFirewallRule").unwrap()
        );
        assert!(
            code.contains("-Protocol TCP -LocalPort 4000 -Profile Private,Domain,Public"),
            "{code}"
        );
        assert!(!code.contains("RemoteAddress"), "{code}");
        assert!(
            !code.contains("UDP") && !code.contains("43100"),
            "обнаружение наружу не открывается: {code}"
        );
        assert!(
            !code.contains("MultiStation LAN"),
            "правила своей сети не трогаются: {code}"
        );
        // Путь программы экранирован так же, как в правилах своей сети, и разбирается обратно целиком.
        let quoted = ps_single_quoted(path);
        let at = code.find("-Program ").expect("-Program") + "-Program ".len();
        let (back, rest) = ps_unquote(&code[at..]).expect("строка закрыта");
        assert_eq!(back, path);
        assert!(rest.is_empty(), "{code}");
        assert_eq!(
            code.matches(&format!("-Program {quoted}")).count(),
            1,
            "{code}"
        );
        // Без известного пути правило не привязано к программе.
        let bare = external_firewall_command(4100, None);
        assert!(
            !bare.contains("-Program") && bare.contains("-LocalPort 4100"),
            "{bare}"
        );
    }

    #[test]
    fn remove_external_firewall_command_drops_only_external_rule() {
        let cmd = remove_external_firewall_command(4000);
        assert!(cmd.trim_start().starts_with("<#"), "{cmd}");
        let code = ps_strip_block_comments(&cmd);
        assert_eq!(code.trim(), "Remove-NetFirewallRule -DisplayName 'MultiStation external TCP 4000' -ErrorAction SilentlyContinue");
        // Имя совпадает с тем, что создаёт команда «Доступ снаружи» на этом же порту.
        assert!(external_firewall_command(4000, None)
            .contains("New-NetFirewallRule -DisplayName 'MultiStation external TCP 4000'"));
    }

    #[test]
    fn firewall_command_without_program() {
        let cmd = lan_firewall_command(4001, 43100, None);
        assert!(!cmd.contains("-Program"), "{cmd}");
        assert!(cmd.contains("-LocalPort 4001"), "{cmd}");
        assert!(cmd.contains("-Profile Private,Domain"), "{cmd}");
        assert_eq!(
            cmd.matches("-RemoteAddress LocalSubnet").count(),
            2,
            "{cmd}"
        );
    }
}

#[cfg(test)]
mod external_access_tests {
    use super::*;
    use tower::ServiceExt;

    fn open_node(advertise: &str) -> (tempfile::TempDir, Arc<Node>) {
        let dir = tempfile::tempdir().unwrap();
        let node = Node::open(crate::NodeConfig {
            data_dir: dir.path().to_path_buf(),
            node_name: "ext".into(),
            local_port: 0,
            peer_port: 4000,
            advertise_url: Some(advertise.to_string()),
        })
        .unwrap();
        (dir, node)
    }

    async fn health_from(node: &Arc<Node>, from: &str) -> u16 {
        let mut req = axum::http::Request::builder()
            .uri("/api/peer/health")
            .body(axum::body::Body::empty())
            .unwrap();
        let addr: std::net::SocketAddr = from.parse().unwrap();
        req.extensions_mut()
            .insert(axum::extract::ConnectInfo(addr));
        peer_router(Arc::clone(node))
            .oneshot(req)
            .await
            .unwrap()
            .status()
            .as_u16()
    }

    /// Включённый Yggdrasil открывает его сети только пути контактов.
    #[tokio::test]
    async fn yggdrasil_sources_reach_contact_paths_only() {
        let (_dir, node) = open_node("http://192.168.1.5:4000");
        let status = |path: &'static str| {
            let node = Arc::clone(&node);
            async move {
                let mut req = axum::http::Request::builder()
                    .method("POST")
                    .uri(path)
                    .body(axum::body::Body::from("{}"))
                    .unwrap();
                let addr: std::net::SocketAddr = "[201:abcd::1]:5000".parse().unwrap();
                req.extensions_mut()
                    .insert(axum::extract::ConnectInfo(addr));
                let res = peer_router(node).oneshot(req).await.unwrap();
                let code = res.status().as_u16();
                let body = axum::body::to_bytes(res.into_body(), 4096).await.unwrap();
                (
                    code,
                    String::from_utf8_lossy(&body).contains("external access is disabled"),
                )
            }
        };
        let contact = "/api/peer/contact/message";
        assert_eq!(
            status(contact).await,
            (403, true),
            "выключено — закрыто всё"
        );
        node.set_setting("ygg_enabled", "1").unwrap();
        assert!(!status(contact).await.1, "контакт проходит");
        assert!(!status("/api/peer/contact/request").await.1);
        for path in [
            "/api/peer/join",
            "/api/peer/keys",
            "/api/peer/sync/pull",
            "/api/peer/sync/push",
            "/api/peer/tunnel/poll",
            "/api/peer/tunnel/contact/poll",
            "/t/abc/api/peer/health",
        ] {
            assert_eq!(status(path).await, (403, true), "{path}");
        }
        assert_eq!(health_from(&node, "[201:abcd::1]:5000").await, 403);
    }

    fn security_log_entries(node: &Arc<Node>) -> usize {
        let v = crate::applog::list(node, 500, false, None, Some("security")).unwrap();
        v["entries"].as_array().map(|a| a.len()).unwrap_or(0)
    }

    #[tokio::test]
    async fn internet_sources_are_refused_until_external_access_is_enabled() {
        let (_dir, node) = open_node("http://192.168.1.5:4000");
        // Своя сеть отвечает всегда.
        for from in [
            "127.0.0.1:5000",
            "[::1]:5000",
            "192.168.1.20:5000",
            "[::ffff:192.168.1.20]:5000",
            "[fe80::1]:5000",
            "[fd00::7]:5000",
            "10.0.0.3:5000",
        ] {
            assert_eq!(health_from(&node, from).await, 200, "{from}");
        }
        // Интернет — 403, пока «Доступ снаружи» выключен (по умолчанию).
        for from in [
            "[2001:db8::1]:5000",
            "203.0.113.9:5000",
            "[::ffff:203.0.113.9]:5000",
        ] {
            assert_eq!(health_from(&node, from).await, 403, "{from}");
        }
        // Без лога-спама: одна запись на серию отказов.
        assert_eq!(security_log_entries(&node), 1);
        assert_eq!(node.dos.external_rejected_total(), 3);
        // Чёрный список и ограничитель отказы извне не трогают.
        assert!(crate::knocks::list_knocks(&node, 50).unwrap().is_empty());
        // Переключение действует сразу, без перезапуска.
        node.set_setting("reach_enabled", "1").unwrap();
        assert_eq!(health_from(&node, "[2001:db8::1]:5000").await, 200);
        node.set_setting("reach_enabled", "0").unwrap();
        assert_eq!(health_from(&node, "[2001:db8::1]:5000").await, 403);
        // Посредник семьи принимает запросы извне.
        node.set_setting("tunnel_hub", "1").unwrap();
        assert_eq!(health_from(&node, "203.0.113.9:5000").await, 200);
    }

    #[tokio::test]
    async fn node_advertised_on_public_address_accepts_internet() {
        let (_dir, node) = open_node("http://203.0.113.7:4100");
        assert_eq!(health_from(&node, "[2001:db8::1]:5000").await, 200);
        assert_eq!(health_from(&node, "198.51.100.3:5000").await, 200);
        // Тот же узел получает и внешнюю команду брандмауэра (на Windows), без включения «Доступа снаружи».
        let Json(v) = network_lan_info(State(Arc::clone(&node))).await.unwrap();
        if cfg!(windows) {
            let ext = v["firewall_command_external"]
                .as_str()
                .expect("публичный advertise_url");
            assert!(ext.contains("'MultiStation external TCP 4000'"), "{ext}");
        } else {
            assert!(v["firewall_command_external"].is_null());
        }
    }

    #[tokio::test]
    async fn lan_info_reports_platform_dual_stack_and_firewall_command() {
        let (_dir, node) = open_node("http://192.168.1.5:4000");
        node.peer_dual_stack
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let Json(v) = network_lan_info(State(Arc::clone(&node))).await.unwrap();
        assert_eq!(v["is_windows"], json!(cfg!(windows)));
        assert_eq!(v["dual_stack"], json!(true));
        if cfg!(windows) {
            let cmd = v["firewall_command"].as_str().expect("команда на Windows");
            assert!(
                cmd.contains("-RemoteAddress LocalSubnet") && cmd.contains("-LocalPort 4000"),
                "{cmd}"
            );
            // «Доступ снаружи» выключен, адрес частный: внешней команды нет, команда возврата есть всегда.
            assert!(v["firewall_command_external"].is_null(), "{v}");
            let remove = v["firewall_command_remove_external"]
                .as_str()
                .expect("команда возврата");
            assert!(
                remove.contains(
                    "Remove-NetFirewallRule -DisplayName 'MultiStation external TCP 4000'"
                ),
                "{remove}"
            );
            node.set_setting("reach_enabled", "1").unwrap();
            let Json(v) = network_lan_info(State(Arc::clone(&node))).await.unwrap();
            let ext = v["firewall_command_external"]
                .as_str()
                .expect("внешняя команда при «Доступе снаружи»");
            assert!(
                ext.contains("'MultiStation external TCP 4000'")
                    && ext.contains("Private,Domain,Public"),
                "{ext}"
            );
            assert!(!ext.contains("LocalSubnet"), "{ext}");
            node.set_setting("reach_enabled", "0").unwrap();
            let Json(v) = network_lan_info(State(Arc::clone(&node))).await.unwrap();
            assert!(v["firewall_command_external"].is_null(), "{v}");
        } else {
            assert!(v["firewall_command"].is_null());
            assert!(v["firewall_command_external"].is_null());
            assert!(v["firewall_command_remove_external"].is_null());
            node.set_setting("reach_enabled", "1").unwrap();
            let Json(v) = network_lan_info(State(Arc::clone(&node))).await.unwrap();
            assert!(
                v["firewall_command_external"].is_null(),
                "на не-Windows null и при «Доступе снаружи»"
            );
        }
        // reach::status: IPv6 и флаг dual-stack.
        let st = crate::reach::status(&node);
        assert_eq!(st["dual_stack"], json!(true));
        node.peer_dual_stack
            .store(false, std::sync::atomic::Ordering::Relaxed);
        let st = crate::reach::status(&node);
        assert_eq!(st["dual_stack"], json!(false));
        assert_eq!(st["ipv6"], json!([]));
    }
}

#[cfg(test)]
mod media_store_tests {
    use super::*;

    /// Разбор медиатеки телефона однажды замирал навсегда: список исключённых папок спрашивался при занятой базе.
    #[test]
    fn android_media_indexing_does_not_deadlock() {
        let dir = tempfile::tempdir().unwrap();
        let node = Node::open(crate::NodeConfig {
            data_dir: dir.path().to_path_buf(),
            node_name: "phone".into(),
            local_port: 0,
            peer_port: 0,
            advertise_url: None,
        })
        .unwrap();
        let (done, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || done.send(index_media_store(&node).is_ok()));
        assert_eq!(
            wait.recv_timeout(std::time::Duration::from_secs(10)),
            Ok(true)
        );
    }
}
