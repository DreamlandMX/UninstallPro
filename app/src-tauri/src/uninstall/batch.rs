//! 批量卸载里不依赖系统的部分：每项的状态，以及把多个程序的残留合并成一份（去重、统一编号）。

use crate::leftovers::Leftover;
use serde::Serialize;
use std::collections::HashSet;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ItemState {
    /// 还没轮到
    Waiting,
    Running,
    /// 卸载程序结束且卸载项已消失
    Finished,
    /// 卸载程序结束但程序还在（取消、失败或要重启）
    StillRegistered,
    /// 用户跳过，或停止了全部
    Skipped,
    /// 开始前就不能卸载（没有卸载程序等），或运行出错
    Failed,
}

impl ItemState {
    /// 只有确实卸掉了的才扫描残留
    pub fn scan_leftovers(self) -> bool {
        self == ItemState::Finished
    }
}

/// 多个程序的残留合并：同一个东西只出现一次（归第一个发现它的程序），编号在整批里唯一。
/// 输入是 (第几个程序, 它的残留)，输出同样的结构，每个残留的 `id` 改成全局编号。
pub fn merge(per_item: Vec<(usize, Vec<Leftover>)>) -> Vec<(usize, Vec<Leftover>)> {
    let mut seen: HashSet<(crate::leftovers::LeftoverKind, String, Option<String>)> = HashSet::new();
    let mut next = 0usize;
    per_item
        .into_iter()
        .map(|(item, ls)| {
            let kept = ls
                .into_iter()
                .filter(|l| {
                    let key = (l.kind, l.target.to_lowercase(), l.value.as_ref().map(|v| v.to_lowercase()));
                    seen.insert(key)
                })
                .map(|mut l| {
                    l.id = next;
                    next += 1;
                    l
                })
                .collect();
            (item, kept)
        })
        .collect()
}

/// 选中的全局编号按程序分组：返回 (第几个程序, 它被选中的残留)
pub fn pick<'a>(groups: &'a [(usize, Vec<Leftover>)], ids: &[usize]) -> Vec<(usize, Vec<&'a Leftover>)> {
    groups
        .iter()
        .map(|(item, ls)| (*item, ls.iter().filter(|l| ids.contains(&l.id) && l.blocked.is_none()).collect::<Vec<_>>()))
        .filter(|(_, ls)| !ls.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::leftovers::{Confidence, LeftoverKind};

    fn lo(kind: LeftoverKind, target: &str, value: Option<&str>) -> Leftover {
        Leftover {
            id: 99,
            kind,
            target: target.into(),
            value: value.map(str::to_string),
            name: None,
            bytes: None,
            confidence: Confidence::High,
            reason: String::new(),
            checked: true,
            blocked: None,
            driver: false,
        }
    }

    #[test]
    fn merge_dedupes_and_renumbers() {
        let a = vec![lo(LeftoverKind::Dir, r"C:\A", None), lo(LeftoverKind::RegKey, r"HKCU\Software\Shared", None)];
        let b = vec![
            lo(LeftoverKind::RegKey, r"hkcu\software\shared", None), // 和 A 的重复（大小写不同）
            lo(LeftoverKind::Dir, r"C:\B", None),
            lo(LeftoverKind::RegValue, r"HKCU\Run", Some("B")),
        ];
        let c = vec![lo(LeftoverKind::RegValue, r"HKCU\Run", Some("C"))]; // 同一个键的不同值不算重复
        let out = merge(vec![(0, a), (2, b), (3, c)]);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].1.len(), 2);
        assert_eq!(out[1].0, 2);
        assert_eq!(out[1].1.iter().map(|l| l.target.as_str()).collect::<Vec<_>>(), [r"C:\B", r"HKCU\Run"]);
        assert_eq!(out[2].1.len(), 1);
        let ids: Vec<usize> = out.iter().flat_map(|(_, ls)| ls.iter().map(|l| l.id)).collect();
        assert_eq!(ids, [0, 1, 2, 3, 4]);
    }

    #[test]
    fn pick_groups_by_program_and_skips_blocked() {
        let mut blocked = lo(LeftoverKind::Dir, r"C:\Windows", None);
        blocked.blocked = Some("系统目录".into());
        let groups = merge(vec![
            (0, vec![lo(LeftoverKind::Dir, r"C:\A", None), blocked]),
            (1, vec![lo(LeftoverKind::Dir, r"C:\B", None)]),
            (2, vec![lo(LeftoverKind::Dir, r"C:\C", None)]),
        ]);
        let p = pick(&groups, &[0, 1, 3]);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].0, 0);
        assert_eq!(p[0].1.len(), 1); // 被禁止的 1 号不算
        assert_eq!(p[1].0, 2);
        assert!(pick(&groups, &[]).is_empty());
    }

    #[test]
    fn only_finished_items_are_scanned() {
        assert!(ItemState::Finished.scan_leftovers());
        for s in [ItemState::Waiting, ItemState::Running, ItemState::StillRegistered, ItemState::Skipped, ItemState::Failed] {
            assert!(!s.scan_leftovers());
        }
    }
}
