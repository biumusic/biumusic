import React, { useCallback, useState } from "react";

import { Spinner } from "@heroui/react";

import VirtualGridPageList from "@/components/virtual-grid-page-list";
import { getRelationRelations } from "@/service/relation-relations";
import { type SearchUserItem } from "@/service/web-interface-search-type";

import SearchBlocked from "../search-blocked";
import { searchByType, useSearchList } from "../use-search-list";
import SearchHeader from "./search-header";
import UserCard from "./user-card";
import { getSortParams, type SearchUserItemWithRelation, type UserSortKey } from "./utils";

interface UserListProps {
  keyword: string;
  getScrollElement: () => HTMLElement | null;
}

export default function UserList({ keyword, getScrollElement }: UserListProps) {
  const [sortKey, setSortKey] = useState<UserSortKey>("default");

  const fetchPage = useCallback(
    async (pn: number, signal: AbortSignal) => {
      const { order, order_sort } = getSortParams(sortKey);
      const res = await searchByType<SearchUserItem>(
        {
          search_type: "bili_user",
          keyword,
          page: pn,
          page_size: 24,
          order,
          order_sort,
        },
        signal,
      );
      let items: SearchUserItemWithRelation[] = [];
      const rawItems = res?.data?.result ?? [];
      const total = res?.data?.numResults ?? 0;

      if (rawItems.length > 0) {
        try {
          const fids = rawItems.map(item => item.mid).join(",");
          const relationRes = await getRelationRelations({ fids });
          if (relationRes.code === 0 && relationRes.data) {
            items = rawItems.map(item => {
              const rel = relationRes.data[item.mid];
              // attribute: 0:未关注 1:悄悄关注 2:已关注 6:已互粉 128:已拉黑
              const is_followed = rel ? rel.attribute === 2 || rel.attribute === 6 : false;
              return { ...item, is_followed };
            });
          } else {
            items = rawItems.map(item => ({ ...item, is_followed: false }));
          }
        } catch {
          items = rawItems.map(item => ({ ...item, is_followed: false }));
        }
      }

      return { items, total };
    },
    [keyword, sortKey],
  );

  const { list, initialLoading, loadingMore, blocked, hasMore, loadMore, retry } = useSearchList(fetchPage);

  if (initialLoading) {
    return (
      <div className="flex min-h-[280px] items-center justify-center">
        <Spinner label="加载中" />
      </div>
    );
  }

  const renderItem = (u: SearchUserItemWithRelation) => <UserCard key={u.mid} u={u} />;

  return (
    <>
      <SearchHeader sortKey={sortKey} onSortChange={setSortKey} />
      {(!blocked || list.length > 0) && (
        <VirtualGridPageList
          items={list}
          itemKey="mid"
          renderItem={renderItem}
          getScrollElement={getScrollElement}
          onLoadMore={loadMore}
          hasMore={hasMore}
          loading={loadingMore}
          rowHeight={240}
          className="px-4"
        />
      )}
      {blocked && <SearchBlocked onRetry={retry} />}
    </>
  );
}
