use pumpkin_plugin_api::{Player, Server, server::CommandSender as ServerSender};

// Cliques curtos seguros (sem risco de trap do enum Sound no host WASM).
pub fn click(_p: &Player) {}
pub fn ok(_p: &Player) {}
pub fn deny(_p: &Player) {}
pub fn chime(_p: &Player) {}

pub async fn play_at(
    server: &Server,
    player: &Player,
    sound_id: &str,
    vol: f32,
    pitch: f32,
    enabled: bool,
) {
    if !enabled {
        return;
    }
    let name = player.get_name();
    let (x, y, z) = player.get_position();
    let cmd = format!("playsound {sound_id} master {name} {x:.1} {y:.1} {z:.1} {vol:.2} {pitch:.2}");
    server.execute_command(cmd, ServerSender::Console).await;
}

pub async fn broadcast(server: &Server, sound_id: &str, vol: f32, pitch: f32, enabled: bool) {
    if !enabled {
        return;
    }
    for p in server.get_all_players() {
        play_at(server, &p, sound_id, vol, pitch, true).await;
    }
}
