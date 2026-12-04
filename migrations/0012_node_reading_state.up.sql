-- 0012: 阅读状态位（read-later PRD R2）。
--
-- 语义：承载「已存未读 / 读过 / 细读」三态，与 verdict v2、attention_observation 的
-- 「复审」语义正交（阅读进度 ≠ 复审结论）。是 node 的**轻量派生列**，非双时态事实。
--
-- 只加 `node`，**不加 node_history**：reading_state 不进 history() 显式列清单（同 0008
-- embedding_4096 派生列策略），也不进 save() 的 INSERT/UPDATE 列清单——新行取 DB DEFAULT
-- 'unread'，变更走 mark_read 轻量 UPDATE（不 bump tx_from、不写历史）。
-- capture 双实现金标（Rust capture_domain.rs 的 fresh-node INSERT）因此零改动（护栏 F-PARITY）。
--
-- 部分索引：只覆盖「静态轨未读」候选，服务 daily /browse mode=review-later 的未读优先排序。
ALTER TABLE public.node ADD COLUMN reading_state text NOT NULL DEFAULT 'unread'
    CHECK (reading_state IN ('unread', 'read', 'studied'));

CREATE INDEX node_unread_idx ON public.node (created_at DESC)
    WHERE reading_state = 'unread' AND track = 'static';
