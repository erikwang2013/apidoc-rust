//! v2 codegen 模板引擎测试：变量与未定义保留、单层/嵌套 each、空列表、
//! 未闭合块不 panic、三个内置模板的产出标记、find 覆盖规则。

use apidoc::codegen::{find, render, TEMPLATES};
use apidoc::{ApiDoc, ApidocConfig, CodegenTemplate, DocEndpoint, TableDef, TableField};
use std::time::{Duration, Instant};

fn ep(title: &str, url: &str, method: &str, group: &str, author: &str) -> DocEndpoint {
    DocEndpoint {
        title: title.into(),
        url: url.into(),
        method: method.into(),
        group: group.into(),
        author: author.into(),
        desc: format!("{title}的说明"),
        ..Default::default()
    }
}

/// 全量 fixture：2 个 endpoint（同组、同名 url 不同 method）+ 1 张表 3 个字段，
/// 覆盖 required/default/desc/mock 的有值与缺省。
fn full_doc() -> ApiDoc {
    ApiDoc {
        config: ApidocConfig {
            title: "示例 API".into(),
            description: Some("演示文档".into()),
            tables: vec![TableDef {
                key: "user".into(),
                title: "用户表".into(),
                fields: vec![
                    TableField {
                        name: "id".into(),
                        ty: "INTEGER".into(),
                        required: true,
                        default: Some("0".into()),
                        desc: Some("主键".into()),
                        mock: Some("1".into()),
                    },
                    TableField {
                        name: "nickname".into(),
                        ty: "VARCHAR(32)".into(),
                        required: false,
                        default: None,
                        desc: None,
                        mock: None,
                    },
                    TableField {
                        name: "email".into(),
                        ty: "VARCHAR(128)".into(),
                        required: true,
                        default: None,
                        desc: Some("邮箱".into()),
                        mock: None,
                    },
                ],
            }],
            ..Default::default()
        },
        endpoints: vec![
            ep("用户列表", "/api/user", "GET", "user", "张三"),
            ep("新建用户", "/api/user", "POST", "user", "李四"),
        ],
        apps: Vec::new(),
    }
}

/// 最小 fixture：无 description、无 tables、无 endpoints。
fn bare_doc() -> ApiDoc {
    ApiDoc {
        config: ApidocConfig {
            title: "空文档".into(),
            ..Default::default()
        },
        endpoints: Vec::new(),
        apps: Vec::new(),
    }
}

/// 3 个 endpoint 的最小 fixture：深度测试用（叶子数 = 3^n，易断言）。
fn three_eps_doc() -> ApiDoc {
    ApiDoc {
        config: ApidocConfig::default(),
        endpoints: (0..3)
            .map(|i| ep(&format!("E{i}"), &format!("/e/{i}"), "GET", "g", ""))
            .collect(),
        apps: Vec::new(),
    }
}

/// n 个空 endpoint：展开预算边界测试用（模板不读字段，构造极廉价）。
fn flat_doc(n: usize) -> ApiDoc {
    ApiDoc {
        config: ApidocConfig::default(),
        endpoints: vec![DocEndpoint::default(); n],
        apps: Vec::new(),
    }
}

#[test]
fn plain_text_without_tags_is_returned_as_is() {
    let t = "没有任何标签的纯文本\n第二行";
    assert_eq!(render(t, &full_doc()), t);
}

#[test]
fn variables_resolve_and_unknown_keys_stay_verbatim() {
    let out = render("{{title}}|{{description}}|{{nope}}|{{ nope }}", &full_doc());
    assert_eq!(out, "示例 API|演示文档|{{nope}}|{{ nope }}");
    // description 为 None → 空串（已定义的空值，不是未定义）
    assert_eq!(render("[{{description}}]", &bare_doc()), "[]");
    // 顶层只认 title/description
    assert_eq!(render("{{url}}", &full_doc()), "{{url}}");
}

#[test]
fn each_over_endpoints_binds_item_fields() {
    let out = render(
        "{{#each endpoints}}[{{method}} {{url}} {{group}} {{author}}]{{/each}}",
        &full_doc(),
    );
    assert_eq!(out, "[GET /api/user user 张三][POST /api/user user 李四]");
    // 块内未定义名仍原样保留
    assert_eq!(
        render("{{#each endpoints}}{{bogus}}{{/each}}", &full_doc()),
        "{{bogus}}{{bogus}}"
    );
}

#[test]
fn nested_each_over_tables_and_fields() {
    let tpl = "{{#each tables}}T:{{key}}/{{title}}\n\
               {{#each fields}}  {{name}} {{ty}} req={{required}} d={{default}} \
               desc={{desc}} mock={{mock}} nn=[{{not_null}}] dc=[{{default_clause}}]{{comma}}\n\
               {{/each}}{{/each}}";
    let out = render(tpl, &full_doc());
    let expect = "T:user/用户表\n\
                  \x20 id INTEGER req=true d=0 desc=主键 mock=1 nn=[ NOT NULL] dc=[ DEFAULT 0],\n\
                  \x20 nickname VARCHAR(32) req=false d= desc= mock= nn=[] dc=[],\n\
                  \x20 email VARCHAR(128) req=true d= desc=邮箱 mock= nn=[ NOT NULL] dc=[]\n";
    assert_eq!(out, expect);
    // 作用域链：fields 块内未命中的名字回落到外层 tables 块
    assert_eq!(
        render(
            "{{#each tables}}{{#each fields}}{{key}}.{{name}};{{/each}}{{/each}}",
            &full_doc()
        ),
        "user.id;user.nickname;user.email;"
    );
}

#[test]
fn empty_or_missing_lists_render_empty() {
    assert_eq!(render("A{{#each endpoints}}X{{/each}}B", &bare_doc()), "AB");
    assert_eq!(render("A{{#each tables}}X{{/each}}B", &bare_doc()), "AB");
    assert_eq!(render("A{{#each nonsense}}X{{/each}}B", &full_doc()), "AB");
    // fields 不在任何表块内 → 不可得 → 空
    assert_eq!(render("A{{#each fields}}X{{/each}}B", &full_doc()), "AB");
}

#[test]
fn unclosed_blocks_are_kept_verbatim_without_panic() {
    // 未闭合 each：整段原样
    let t = "前{{#each endpoints}}后";
    assert_eq!(render(t, &full_doc()), t);
    // 外层未闭合（内层完整）：仍整段原样
    let t = "{{#each tables}}x{{#each fields}}y{{/each}}";
    assert_eq!(render(t, &full_doc()), t);
    // 标签本身没闭合
    let t = "A{{title";
    assert_eq!(render(t, &full_doc()), t);
    // 游离的 /each
    let t = "A{{/each}}B";
    assert_eq!(render(t, &full_doc()), t);
}

#[test]
fn nesting_at_the_cap_is_left_unexpanded_and_returns_immediately() {
    // 33 层：前 32 层各展开 1 次（full_doc 恰有 1 张表），第 33 个块触到
    // MAX_DEPTH=32 → 整段原样保留，不展开、不递归
    let tpl = format!(
        "{}X{}",
        "{{#each tables}}".repeat(33),
        "{{/each}}".repeat(33)
    );
    let t0 = Instant::now();
    let out = render(&tpl, &full_doc());
    let took = t0.elapsed();
    assert_eq!(out, "{{#each tables}}X{{/each}}", "超限块应原样保留");
    assert!(
        took < Duration::from_secs(1),
        "应在毫秒级返回，实测 {took:?}"
    );
}

#[test]
fn very_deep_nesting_does_not_stack_overflow() {
    // 无上限时 2 万层递归会栈溢出（fatal runtime error，进程 abort）；
    // 有上限后第 33 层起不再展开，只剩原样文本
    const N: usize = 20_000;
    let tpl = format!("{}X{}", "{{#each tables}}".repeat(N), "{{/each}}".repeat(N));
    let t0 = Instant::now();
    let out = render(&tpl, &full_doc());
    let took = t0.elapsed();
    assert!(out.contains('X'));
    assert_eq!(out.matches("{{#each tables}}").count(), N - 32);
    assert_eq!(out.matches("{{/each}}").count(), N - 32);
    // 实测 debug ~0.8s（32 层 × 2 万标签的扫描开销，线性）；上界只防退化成挂死
    assert!(
        took < Duration::from_secs(5),
        "应在时限内返回，实测 {took:?}"
    );
}

#[test]
fn depth_12_self_nesting_is_cut_by_budget_and_keeps_raw_text() {
    // 12 层 < 深度上限 32，但 3^12=531441 叶 > 展开预算 100_000：预算中途耗尽，
    // 在展开中的祖先链一并回退 → 整段渲染结果就是模板原文（未展开的 {{#each 可见，
    // 证明是显式截断而非静默丢内容）；末尾再挂一个普通块验证"后续块同样原样"
    let nested = format!(
        "{}X{}",
        "{{#each endpoints}}".repeat(12),
        "{{/each}}".repeat(12)
    );
    let tpl = nested + "|{{#each endpoints}}Y{{/each}}";
    let doc = three_eps_doc();
    let t0 = Instant::now();
    let out = render(&tpl, &doc);
    let took = t0.elapsed();
    eprintln!("depth12 self-nest render took {took:?}");
    assert_eq!(
        out, tpl,
        "超预算 → 整块+祖先链回退为原文，后续块同样原样，不半展开"
    );
    assert!(
        took < Duration::from_secs(1),
        "应在时限内返回，实测 {took:?}"
    );
    // 预算计数确定性：同输入同样输出
    assert_eq!(out, render(&tpl, &doc));
}

#[test]
fn normal_nesting_within_budget_fully_expands() {
    // 3 层 × 3 endpoint = 27 叶，远低于预算 → 完整展开，不得误伤
    let tpl =
        "{{#each endpoints}}{{#each endpoints}}{{#each endpoints}}X{{/each}}{{/each}}{{/each}}";
    let out = render(tpl, &three_eps_doc());
    assert_eq!(out.matches('X').count(), 27);
    assert!(!out.contains("{{"), "预算内不应残留未展开标签");
}

#[test]
fn expansion_budget_boundary() {
    let tpl = "{{#each endpoints}}X{{/each}}";
    // 恰好 100_000 次 item 迭代：预算内，完整展开
    let out = render(tpl, &flat_doc(100_000));
    assert_eq!(out.matches('X').count(), 100_000);
    assert!(!out.contains("{{"));
    // 100_001 次：剩余预算不够展开整块 → 整块原样保留（不半展开：一个都不展开）
    assert_eq!(render(tpl, &flat_doc(100_001)), tpl);
}

#[test]
fn builtin_api_ts_has_a_function_per_endpoint_with_url_and_method() {
    let t = find("api.ts", &[]).expect("内置 api.ts 缺失");
    let doc = full_doc();
    let out = render(t, &doc);
    assert!(out.contains("示例 API"), "顶部应有 config.title 注释");
    for e in &doc.endpoints {
        assert!(
            out.contains(&format!("{} {}", e.method, e.url)),
            "缺 method+url: {}",
            e.url
        );
        // url/method 落进 JS 代码位，必须走 JSON 字面量变量
        assert!(
            out.contains(&format!("fetch({:?}, {{ method: {:?} }})", e.url, e.method)),
            "函数体应 fetch 对应 url（{}）",
            e.url
        );
        assert!(
            out.contains(&format!("[{:?} + \" \" + {:?}]", e.method, e.url)),
            "对象键应为 method+url 计算键（{}）",
            e.url
        );
        assert!(out.contains(&e.title), "缺 title: {}", e.title);
    }
    assert!(out.contains("分组: user"), "应逐条标注 group");
    assert_eq!(
        out.matches("async (): Promise<unknown> => {").count(),
        doc.endpoints.len(),
        "每个 endpoint 应有且仅有一个函数"
    );
    assert!(!out.contains("{{"), "不应残留未解析标签");
}

#[test]
fn builtin_handler_rs_has_a_skeleton_per_endpoint() {
    let t = find("handler.rs", &[]).expect("内置 handler.rs 缺失");
    let doc = full_doc();
    let out = render(t, &doc);
    for e in &doc.endpoints {
        assert!(
            out.contains(&format!("// {} {} {}", e.title, e.method, e.url)),
            "缺注释行: {}",
            e.url
        );
        assert!(
            out.contains(&format!("fn {}_{}() {{}}", e.method, e.group)),
            "缺函数骨架"
        );
    }
    assert_eq!(out.matches("() {}").count(), doc.endpoints.len());
    assert!(out.contains("示例 API"));
    assert!(!out.contains("{{"), "不应残留未解析标签");
}

#[test]
fn builtin_schema_sql_creates_tables_with_fields() {
    let t = find("schema.sql", &[]).expect("内置 schema.sql 缺失");
    let out = render(t, &full_doc());
    assert!(out.contains("CREATE TABLE IF NOT EXISTS `user` ("));
    assert!(out.contains("`id` INTEGER NOT NULL DEFAULT 0, -- 主键"));
    assert!(out.contains("`nickname` VARCHAR(32), -- "));
    assert!(out.contains("`email` VARCHAR(128) NOT NULL -- 邮箱"));
    assert!(out.contains(");"));
    assert!(!out.contains(",\n)"), "末字段不能带逗号");
    assert!(!out.contains("{{"), "不应残留未解析标签");
    // 无 tables：只剩注释说明，没有建表语句
    let out = render(t, &bare_doc());
    assert!(!out.contains("CREATE TABLE"));
    assert!(
        out.lines().all(|l| l.is_empty() || l.starts_with("--")),
        "应只剩注释:\n{out}"
    );
}

#[test]
fn find_prefers_custom_and_falls_back_to_builtin() {
    assert!(find("api.ts", &[]).is_some());
    let custom = vec![CodegenTemplate {
        name: "api.ts".into(),
        template: "CUSTOM {{title}}".into(),
    }];
    assert_eq!(find("api.ts", &custom), Some("CUSTOM {{title}}"));
    assert_eq!(
        render(find("api.ts", &custom).unwrap(), &full_doc()),
        "CUSTOM 示例 API"
    );
    assert_eq!(find("missing.ts", &custom), None);
    for name in ["api.ts", "handler.rs", "schema.sql"] {
        assert!(
            TEMPLATES.iter().any(|(n, _)| *n == name),
            "缺内置模板 {name}"
        );
    }
}

#[test]
fn render_is_deterministic() {
    let t = find("api.ts", &[]).unwrap();
    assert_eq!(render(t, &full_doc()), render(t, &full_doc()));
}

// —— 转义回归：表/字段名与描述来自配置，可能撞保留字或带换行 ——

#[test]
fn builtin_schema_sql_quotes_identifiers_and_flattens_comments() {
    let t = find("schema.sql", &[]).expect("内置 schema.sql 缺失");
    let mut doc = bare_doc();
    doc.config.tables = vec![apidoc::TableDef {
        key: "order".into(),
        title: "订单\n表".into(),
        fields: vec![apidoc::TableField {
            name: "select".into(),
            ty: "varchar(10)".into(),
            required: true,
            default: None,
            desc: Some("第一行\n第二行".into()),
            mock: None,
        }],
    }];
    let out = render(t, &doc);
    // 保留字标识符必须加反引号，否则建表语句直接语法错误
    assert!(
        out.contains("CREATE TABLE IF NOT EXISTS `order` ( -- 订单 表"),
        "表名未加引号或注释未折叠:\n{out}"
    );
    assert!(
        out.contains("`select` varchar(10) NOT NULL -- 第一行 第二行"),
        "字段名未加引号或注释未折叠:\n{out}"
    );
    assert!(
        out.lines()
            .all(|l| !l.contains("第二行") || l.contains("第一行 第二行")),
        "注释换行未折叠:\n{out}"
    );
}

#[test]
fn codegen_quote_ident_escapes_backticks() {
    let t = find("schema.sql", &[]).expect("内置 schema.sql 缺失");
    let mut doc = bare_doc();
    doc.config.tables = vec![apidoc::TableDef {
        key: "we`ird".into(),
        title: "t".into(),
        fields: vec![apidoc::TableField {
            name: "a`b".into(),
            ty: "int".into(),
            ..Default::default()
        }],
    }];
    let out = render(t, &doc);
    assert!(
        out.contains("CREATE TABLE IF NOT EXISTS `we``ird`"),
        "反引号未翻倍转义:\n{out}"
    );
    assert!(out.contains("`a``b` int"), "字段反引号未翻倍转义:\n{out}");
}

// —— 转义回归：注解/配置里的引号、换行不得越出所在结构 ——

#[test]
fn builtin_api_ts_escapes_values_into_string_literals() {
    let t = find("api.ts", &[]).expect("内置 api.ts 缺失");
    let doc = ApiDoc {
        config: ApidocConfig {
            title: "标题 */ 出口".into(),
            description: Some("第一行\n第二行".into()),
            ..Default::default()
        },
        endpoints: vec![ep(
            "恶意\"标题",
            "/api/o'brien\";alert(1)//",
            "GET",
            "g",
            "作者*/",
        )],
        apps: Vec::new(),
    };
    let out = render(t, &doc);
    // url 里的引号/分号必须被转义在字符串字面量内部，不能落到代码位
    assert!(
        out.contains(r#"fetch("/api/o'brien\";alert(1)//""#),
        "url 未按 JS 字面量转义:\n{out}"
    );
    assert!(
        !out.contains("alert(1)//\": async"),
        "url 越出了字符串字面量:\n{out}"
    );
    // 换行统一折叠：行注释不会被拆行
    assert!(!out.lines().any(|l| l == "第二行"), "换行未折叠:\n{out}");
    // 注释一律 // 行注释（块注释才会被 `*/` 提前关闭），
    // 所以 `*/` 只会作为普通文本留在注释里，构不成出口
    assert!(!out.contains("/*"), "不应再产出块注释:\n{out}");
}

#[test]
fn sql_default_clause_quotes_strings_and_honours_numbers_and_null() {
    let t = find("schema.sql", &[]).expect("内置 schema.sql 缺失");
    let mut doc = bare_doc();
    doc.config.tables = vec![TableDef {
        key: "t".into(),
        title: "t".into(),
        fields: vec![
            TableField {
                name: "a".into(),
                ty: "varchar(10)".into(),
                default: Some("hello".into()),
                ..Default::default()
            },
            TableField {
                name: "b".into(),
                ty: "varchar(10)".into(),
                default: Some("it's".into()),
                ..Default::default()
            },
            TableField {
                name: "c".into(),
                ty: "int".into(),
                default: Some("0".into()),
                ..Default::default()
            },
            TableField {
                name: "d".into(),
                ty: "int".into(),
                default: Some("NULL".into()),
                ..Default::default()
            },
            TableField {
                name: "e".into(),
                ty: "float".into(),
                default: Some("-1.5".into()),
                ..Default::default()
            },
        ],
    }];
    let out = render(t, &doc);
    assert!(
        out.contains("`a` varchar(10) DEFAULT 'hello'"),
        "字符串默认值应加引号:\n{out}"
    );
    assert!(
        out.contains("`b` varchar(10) DEFAULT 'it''s'"),
        "内部单引号应翻倍:\n{out}"
    );
    assert!(
        out.contains("`c` int DEFAULT 0"),
        "数字默认值不应加引号:\n{out}"
    );
    assert!(
        out.contains("`d` int DEFAULT NULL"),
        "NULL 不应加引号:\n{out}"
    );
    assert!(
        out.contains("`e` float DEFAULT -1.5"),
        "负数默认值不应加引号:\n{out}"
    );
}

#[test]
fn render_selected_filters_endpoints_and_keeps_doc_values() {
    let doc = full_doc();
    let selected = [&doc.endpoints[1]];
    let out = apidoc::codegen::render_selected(
        "{{title}}:{{#each endpoints}}{{title}} {{method}} {{url}};{{/each}}",
        &doc,
        &selected,
    );
    assert!(out.starts_with("示例 API:"), "顶层变量照常渲染: {out}");
    assert!(out.contains("新建用户 POST /api/user;"), "{out}");
    assert!(!out.contains("用户列表"), "未勾选端点不得渲染: {out}");
    assert_eq!(out.matches(';').count(), 1);
}
