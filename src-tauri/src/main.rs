// 发布版使用 Windows 子系统，避免额外弹出一个控制台窗口（debug 版保留控制台方便看日志）
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    crab_lib::run()
}
