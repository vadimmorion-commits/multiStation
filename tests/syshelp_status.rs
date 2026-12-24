//! «Состояние компьютера» на системе без Windows (например, Android): обычный ответ без ошибок.

use dpp::db::{Node, NodeConfig};
use dpp::syshelp::{self, PowerReading, SystemOps};

/// Система не Windows: реестра, служб и батареи нет.
struct NotWindows;

impl SystemOps for NotWindows {
    fn is_windows(&self) -> bool {
        false
    }
    fn is_elevated(&self) -> bool {
        false
    }
    fn read_registry(
        &self,
        _: &str,
        _: &str,
        _: &str,
    ) -> Result<Option<syshelp::RegValue>, String> {
        Err("registry is available only on Windows".to_string())
    }
    fn write_registry(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: Option<&syshelp::RegValue>,
    ) -> Result<(), String> {
        Err("registry is available only on Windows".to_string())
    }
    fn run_command(&self, _: &[&str]) -> Result<(), String> {
        Err("not supported".to_string())
    }
    fn battery(&self) -> PowerReading {
        PowerReading {
            source: "unknown".to_string(),
            ..Default::default()
        }
    }
    fn problem_devices(&self) -> Result<Vec<(String, String, String)>, String> {
        Err("drivers are available only on Windows".to_string())
    }
}

#[test]
fn computer_status_on_non_windows_is_a_plain_unsupported_answer() {
    let dir = tempfile::tempdir().unwrap();
    let node = Node::open(NodeConfig {
        data_dir: dir.path().to_path_buf(),
        node_name: "Phone".to_string(),
        local_port: 0,
        peer_port: 0,
        advertise_url: None,
    })
    .expect("open node");
    let status = syshelp::computer_status(&node, &NotWindows).expect("не ошибка, а обычный ответ");
    assert_eq!(status["supported"], false);
    assert_eq!(status["is_windows"], false);
    assert_eq!(status["system_changes_available"], false);
    assert_eq!(status["elevated"], false);
    assert_eq!(status["power"]["source"], "unknown");
    assert_eq!(status["tweaks_applied"], 0);
}
