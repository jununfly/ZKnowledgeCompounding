-- 0012 down: 撤销阅读状态位。先删部分索引再删列（索引依赖 reading_state）。
DROP INDEX IF EXISTS public.node_unread_idx;
ALTER TABLE public.node DROP COLUMN IF EXISTS reading_state;
