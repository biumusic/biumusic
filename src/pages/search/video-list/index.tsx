import React, { useCallback, useState } from "react";

import { addToast, Spinner } from "@heroui/react";

import { stripHtml } from "@/common/utils/str";
import { formatUrlProtocol } from "@/common/utils/url";
import Empty from "@/components/empty";
import { type SearchVideoItem } from "@/service/web-interface-search-type";
import { useModalStore } from "@/store/modal";
import { usePlayList } from "@/store/play-list";
import { useSettings } from "@/store/settings";

import SearchBlocked from "../search-blocked";
import { searchByType, useSearchList } from "../use-search-list";
import GridList from "./grid-list";
import List from "./list";
import SearchHeader, { type SortOrder } from "./search-header";

export type SearchVideoProps = {
  keyword: string;
  getScrollElement: () => HTMLElement | null;
};

export default function SearchVideo({ keyword, getScrollElement }: SearchVideoProps) {
  const displayMode = useSettings(state => state.displayMode);

  const [musicOnly, setMusicOnly] = useState(true);
  const [order, setOrder] = useState<SortOrder>("totalrank");

  const fetchPage = useCallback(
    async (pn: number, signal: AbortSignal) => {
      const res = await searchByType<SearchVideoItem>(
        {
          search_type: "video",
          keyword,
          page: pn,
          page_size: 24,
          order,
          ...(musicOnly && { tids: 3 }), // 音乐分区ID为3
        },
        signal,
      );
      const items = res?.data?.result ?? [];
      const total = res?.data?.numResults ?? 0;
      return { items, total };
    },
    [keyword, musicOnly, order],
  );

  const { list, initialLoading, loadingMore, blocked, hasMore, loadMore, retry } = useSearchList(fetchPage);

  const handlePlayAll = useCallback(async () => {
    const items = list.map(item => ({
      type: "mv" as const,
      bvid: item.bvid,
      title: item.title,
      cover: formatUrlProtocol(item.pic),
      ownerName: item.author,
      ownerMid: item.mid,
    }));

    await usePlayList.getState().addList(items);
    addToast({ title: `已添加 ${items.length} 首到播放列表`, color: "success" });
  }, [list]);

  const handleMenuAction = useCallback(async (key: string, item: SearchVideoItem) => {
    const musicItem = {
      type: "mv" as const,
      bvid: item.bvid,
      title: item.title,
      cover: formatUrlProtocol(item.pic),
      ownerName: item.author,
      ownerMid: item.mid,
    };

    switch (key) {
      case "play-next":
        usePlayList.getState().addToNext(musicItem);
        addToast({ title: "已添加到下一首播放", color: "success" });
        break;
      case "add-to-playlist":
        usePlayList.getState().addList([musicItem]);
        addToast({ title: "已添加到播放列表", color: "success" });
        break;
      case "favorite":
        useModalStore.getState().onOpenFavSelectModal({
          rid: item.aid,
          type: 2,
          title: `收藏 ${stripHtml(item.title)}`,
        });
        break;
      case "download-audio":
        await window.electron.addMediaDownloadTask({
          outputFileType: "audio",
          title: item.title,
          cover: formatUrlProtocol(item.pic),
          bvid: item.bvid,
        });
        addToast({
          title: "已添加下载任务",
          color: "success",
        });
        break;
      case "download-video":
        await window.electron.addMediaDownloadTask({
          outputFileType: "video",
          title: item.title,
          cover: formatUrlProtocol(item.pic),
          bvid: item.bvid,
        });
        addToast({
          title: "已添加下载任务",
          color: "success",
        });
        break;
      case "bililink":
        window.electron.openExternal(`https://www.bilibili.com/video/${item.bvid}`);
        break;
      default:
        break;
    }
  }, []);

  return (
    <>
      <SearchHeader
        order={order}
        onOrderChange={setOrder}
        musicOnly={musicOnly}
        onMusicOnlyChange={setMusicOnly}
        onPlayAll={handlePlayAll}
        playAllDisabled={initialLoading || list.length === 0}
      />
      {initialLoading && (
        <div className="flex min-h-[280px] items-center justify-center">
          <Spinner label="加载中" />
        </div>
      )}
      {!initialLoading && !blocked && !list?.length && <Empty className="min-h-[280px]" />}
      {!initialLoading && list?.length > 0 && (
        <>
          {displayMode === "card" ? (
            <GridList
              items={list}
              getScrollElement={getScrollElement}
              onMenuAction={handleMenuAction}
              loading={loadingMore}
              hasMore={hasMore}
              onLoadMore={loadMore}
            />
          ) : (
            <List
              items={list}
              getScrollElement={getScrollElement}
              onMenuAction={handleMenuAction}
              loading={loadingMore}
              hasMore={hasMore}
              onLoadMore={loadMore}
            />
          )}
        </>
      )}
      {blocked && <SearchBlocked onRetry={retry} />}
    </>
  );
}
