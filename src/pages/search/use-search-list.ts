import { useCallback, useEffect, useRef, useState } from "react";

import { addToast } from "@heroui/react";
import { isAxiosError } from "axios";
import { delay } from "es-toolkit/promise";

import { getWebInterfaceWbiSearchType, type WebSearchTypeParams } from "@/service/web-interface-search-type";

/** 搜索被 B 站风控拦截，不是没有结果 */
export class SearchBlockedError extends Error {
  name = "SearchBlockedError";
}

const BLOCKED_CODES = new Set([-352, -412, -799]);
const RETRY_DELAY_MS = 1500;

/**
 * 搜索页用的分类搜索。B 站拦截时常返回 code 0，data 里只有 v_voucher、没有 result，不能当成空结果。
 * 拦截是偶发的，所以隔一会儿重试一次；不弹人机验证，因为第 4 代极验的结果提交后 B 站不认可（#66）。
 */
export async function searchByType<T>(params: WebSearchTypeParams, signal: AbortSignal) {
  for (let retried = false; ; retried = true) {
    const res = await getWebInterfaceWbiSearchType<T>(params, { skipGeetest: true }).catch(error => {
      // HTTP 412 是对 IP 的短时封禁，马上重试没有用
      throw isAxiosError(error) && error.response?.status === 412 ? new SearchBlockedError() : error;
    });
    const blocked = BLOCKED_CODES.has(res?.code) || Boolean(res?.data && "v_voucher" in res.data);
    if (!blocked) return res;
    if (retried) throw new SearchBlockedError();
    await delay(RETRY_DELAY_MS, { signal });
  }
}

type FetchPage<T> = (page: number, signal: AbortSignal) => Promise<{ items: T[]; total: number }>;

/** 搜索结果的分页加载。fetchPage 变化（换关键词、换排序）时重新加载，并丢弃旧条件的结果 */
export function useSearchList<T>(fetchPage: FetchPage<T>) {
  const [list, setList] = useState<T[]>([]);
  const [page, setPage] = useState(1);
  const [hasMore, setHasMore] = useState(true);
  const [initialLoading, setInitialLoading] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  const [blocked, setBlocked] = useState(false);
  const controllerRef = useRef<AbortController | null>(null);

  const reload = useCallback(async () => {
    controllerRef.current?.abort();
    const { signal } = (controllerRef.current = new AbortController());
    setInitialLoading(true);
    setLoadingMore(false);
    setBlocked(false);
    setList([]);
    setPage(1);
    setHasMore(true);
    try {
      const { items, total } = await fetchPage(1, signal);
      if (signal.aborted) return;
      setList(items);
      setHasMore(items.length < total);
    } catch (error) {
      if (signal.aborted) return;
      if (error instanceof SearchBlockedError) setBlocked(true);
      else addToast({ title: "加载失败", color: "danger" });
    } finally {
      if (!signal.aborted) setInitialLoading(false);
    }
  }, [fetchPage]);

  const loadMore = useCallback(async () => {
    const signal = controllerRef.current?.signal;
    if (!signal || signal.aborted || loadingMore || !hasMore) return;
    setLoadingMore(true);
    setBlocked(false);
    try {
      const nextPage = page + 1;
      const { items, total } = await fetchPage(nextPage, signal);
      if (signal.aborted) return;
      setList(prev => {
        const newList = [...prev, ...items];
        setHasMore(newList.length < total);
        return newList;
      });
      setPage(nextPage);
    } catch (error) {
      if (signal.aborted) return;
      if (error instanceof SearchBlockedError) setBlocked(true);
      else addToast({ title: "加载更多失败", color: "danger" });
    } finally {
      if (!signal.aborted) setLoadingMore(false);
    }
  }, [page, loadingMore, hasMore, fetchPage]);

  useEffect(() => {
    reload();
    return () => controllerRef.current?.abort();
  }, [reload]);

  return {
    list,
    initialLoading,
    loadingMore,
    blocked,
    // 被拦截后停止自动翻页，否则列表会不停地请求下一页
    hasMore: hasMore && !blocked,
    loadMore,
    /** 重试被拦截的那次加载 */
    retry: list.length ? loadMore : reload,
  };
}
