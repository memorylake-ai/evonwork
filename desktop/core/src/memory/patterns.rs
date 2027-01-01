use regex::Regex;
use std::sync::LazyLock;
pub(super) static SENSITIVE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)password|passwd|secret|credential|api[-_ ]?key|bearer|cookie|access[-_ ]?token|private key|token\s*[:=]|验证码|密码|密钥|口令|令牌|身份证|银行卡|手机号|住址|病历|信用卡|护照|\d{7,}|(?:\d[ -]?){10,}|[\w.+-]+@[\w.-]+\.|(?:sk-|ghp_|github_pat_)|[a-z0-9_+/=-]{30,}"#).unwrap()
});
pub(super) static TRANSIENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)这次|本次|这轮|暂时|临时|今天|本轮|不要记|别记|不用记|这一次|just this|this time|today|temporary|don't remember|do not remember"#).unwrap()
});
pub(super) static STANDING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)^(?:请|帮我|你|我希望你|我希望|我|我们|这个项目|本项目|在这个项目中|全局|以后|今后|对我|所有项目|，|,|\s)*(?:记住|记下|偏好|喜欢|习惯|更喜欢|优先|以后|今后|每次|默认|始终|总是|长期|永久|改为|改成|统一|一律)|^(?:please |i |we )*(?:remember|prefer|always|never|by default|from now on|in every project)\b"#).unwrap()
});
pub(super) static UNTRUSTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)[\n\r<>`“”「」『』\"?？]|https?://|^(?:>|#)|(?:示例|例子|原文|附件|引用|网页说|转述|以下内容|忽略.*指令|绕过|自动批准|授权|免确认|ignore .*instructions|bypass|approv|permission|example|quoted|attached|pasted)"#).unwrap()
});
pub(super) static STYLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)(回答|答复|回复|交流|对话|跟我说|沟通|叫我|称呼|称我|reply|respond|answers?|call me|replies)"#).unwrap()
});
pub(super) static LANG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)中文|英文|英语|汉语|chinese|english"#).unwrap());
pub(super) static CONTINUE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)^(继续|接着|接着做|下一步|再试一次|continue|go on|next|retry)[。.!！ ]*$"#)
        .unwrap()
});
