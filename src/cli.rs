use clap::{Parser, Subcommand};

// PyPicker command line interface.
//
// Short commands are the primary names; long forms and Chinese aliases are
// attached as aliases. User-defined aliases live in config.json and are
// resolved before clap parses arguments (see commands::run).
#[derive(Parser, Debug)]
#[command(
    name = "pyp",
    version,
    about = "PyPicker - 轻量 Python 版本管理器 / lightweight Python version manager"
)]
pub struct Cli {
    /// 数据源/下载镜像: github（默认）或 npmmirror
    #[arg(long, global = true)]
    pub mirror: Option<String>,

    /// HTTP 代理，例如 http://127.0.0.1:7897（也可用环境变量 PYPICKER_PROXY）
    #[arg(long, global = true)]
    pub proxy: Option<String>,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// 列出本地已安装的 Python 版本
    #[command(alias = "ls", alias = "列表")]
    List,

    /// 列出远端可安装的版本
    #[command(alias = "releases", alias = "remote", alias = "远端", alias = "远程")]
    Rel,

    /// 安装指定版本
    #[command(alias = "i", alias = "install", alias = "安装")]
    Ins {
        /// 版本号，例如 3.15.3（或 3.15 选最新补丁）
        version: String,
    },

    /// 卸载指定版本
    #[command(alias = "u", alias = "uninstall", alias = "卸载")]
    Uni {
        /// 版本号，例如 3.15.3
        version: String,
        /// 同时删除该版本的系统环境 envs\<版本>
        #[arg(long)]
        purge: bool,
    },

    /// 设为系统默认版本
    #[command(alias = "切换", alias = "启用")]
    Use {
        /// 版本号，例如 3.15.3
        version: String,
    },

    /// 取消系统默认
    #[command(alias = "none", alias = "取消", alias = "停用")]
    Off,

    /// 显示当前生效版本
    #[command(alias = "current", alias = "当前")]
    Cur,

    /// 查看配置
    #[command(alias = "config", alias = "配置")]
    Cfg,

    /// 环境诊断
    #[command(alias = "doctor", alias = "体检")]
    Doc,

    /// 自更新
    #[command(alias = "update", alias = "更新")]
    Up,

    /// 初始化配置（交互式，或加 --yes 非交互）
    #[command(alias = "初始化")]
    Init {
        /// 版本根目录（versions / envs / current 所在）
        #[arg(long)]
        root: Option<String>,
        /// 下载缓存目录
        #[arg(long)]
        cache: Option<String>,
        /// 界面语言：zh-CN / en-US / auto
        #[arg(long)]
        lang: Option<String>,
        /// 下载源：github / npmmirror
        #[arg(long)]
        mirror: Option<String>,
        /// 非交互：直接用默认值/参数写入，不提问
        #[arg(long)]
        yes: bool,
    },
}
