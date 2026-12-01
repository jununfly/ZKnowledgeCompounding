#!/bin/sh
# Canonical DB-state dump for app-record --db-dump. Fixed UUID seed => byte-stable.
# sA3 sentinel: ingest_with_routing inserts a fresh node with a gen_random_uuid() id that
# cannot be reproduced across the Python oracle and the Rust replay. Its case titles carry
# the `@@ingest@@` prefix; excluding them keeps the random row out of effects (its deterministic
# contract is projected on stdout). No seed/case row uses this title => the 231 existing
# .effects stay byte-identical (title is not a dumped column).
export PGPASSWORD=zkc
psql -h localhost -p 55433 -U postgres -d zkc_metric_record -tA -F'|' -c \
 "SELECT 'node', id, track, decay_score, (archived_at IS NOT NULL) FROM public.node WHERE title NOT LIKE '@@ingest@@%' ORDER BY id;
  SELECT 'edge', src, dst, kind FROM public.edge ORDER BY id;
  SELECT 'claim', id, array_to_string(evidence_refs, ',') FROM public.meta_claim ORDER BY id;
  SELECT 'citation', cited_claim_id FROM public.citation ORDER BY cited_claim_id, id;
  SELECT 'artifact', evidence_refs::text, produced_by FROM public.modeling_artifact ORDER BY id;"
