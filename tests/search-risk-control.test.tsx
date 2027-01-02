import { act } from "react";
import { createRoot, type Root } from "react-dom/client";

import { AxiosError, type AxiosResponse } from "axios";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { searchByType, SearchBlockedError, useSearchList } from "@/pages/search/use-search-list";
import UserList from "@/pages/search/user-list";
import VideoList from "@/pages/search/video-list";
import { useUser } from "@/store/user";

const mocks = vi.hoisted(() => ({ search: vi.fn(), toast: vi.fn(), relations: vi.fn() }));
vi.mock("@/service/web-interface-search-type", () => ({ getWebInterfaceWbiSearchType: mocks.search }));
vi.mock("@/service/relation-relations", () => ({ getRelationRelations: mocks.relations }));
vi.mock("@heroui/react", () => ({
  addToast: mocks.toast,
  Spinner: () => null,
  Button: ({ children, onPress }: { children: React.ReactNode; onPress: () => void }) => (
    <button type="button" onClick={onPress}>
      {children}
    </button>
  ),
}));
vi.mock("@/store/user", async () => ({ useUser: (await import("zustand")).create(() => ({ user: null })) }));
vi.mock("@/store/settings", () => ({ useSettings: vi.fn() }));
vi.mock("@/store/modal", () => ({ useModalStore: vi.fn() }));
vi.mock("@/store/play-list", () => ({ usePlayList: vi.fn() }));
vi.mock("@/pages/search/video-list/search-header", () => ({ default: () => null }));
vi.mock("@/pages/search/video-list/grid-list", () => ({ default: () => null }));
vi.mock("@/pages/search/user-list/search-header", () => ({ default: () => null }));
vi.mock("@/pages/search/user-list/user-card", () => ({ default: () => null }));
vi.mock("@/layout/navbar/login", () => ({
  default: ({ isOpen, onOpenChange }: { isOpen: boolean; onOpenChange: (open: boolean) => void }) =>
    isOpen ? (
      <button type="button" onClick={() => onOpenChange(false)}>
        关闭登录窗口
      </button>
    ) : null,
}));
vi.mock("@/pages/search/video-list/list", () => ({
  default: ({ items }: { items: { title: string }[] }) => <div>{items.map(item => item.title).join()}</div>,
}));

// 2027-01-02 实测：未登录搜索被拦截时就是这个样子，code 是 0，没有 result
const blocked = { code: 0, message: "OK", data: { v_voucher: "voucher" } };
const found = (title: string, numResults = 1) => ({ code: 0, data: { result: [{ title }], numResults } });
const params = { search_type: "video", keyword: "洛天依" } as const;
const signal = () => new AbortController().signal;

let root: Root;
let container: HTMLElement;
const render = (node: React.ReactNode) => act(async () => root.render(node));
const wait = (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));
const click = (text: string) =>
  act(async () =>
    Array.from(document.querySelectorAll("button"))
      .find(button => button.textContent === text)!
      .click(),
  );

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  useUser.setState({ user: null });
  container = document.body.appendChild(document.createElement("div"));
  root = createRoot(container);
});

afterEach(async () => {
  await act(async () => root.unmount());
  container.remove();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

test.each([
  ["code 0 但只有 v_voucher", blocked],
  ["code -352", { code: -352, message: "风控校验失败" }],
])("被拦截（%s）后隔一会儿重试一次，不弹人机验证", async (_name, response) => {
  mocks.search.mockResolvedValueOnce(response).mockResolvedValueOnce(found("歌"));
  const result = searchByType(params, signal());

  await vi.advanceTimersByTimeAsync(1000);
  expect(mocks.search).toHaveBeenCalledTimes(1);
  await vi.advanceTimersByTimeAsync(1000);
  await expect(result).resolves.toEqual(found("歌"));
  expect(mocks.search.mock.calls).toEqual([
    [params, { skipGeetest: true }],
    [params, { skipGeetest: true }],
  ]);
});

test("重试后仍被拦截就报错，不再继续请求", async () => {
  mocks.search.mockResolvedValue(blocked);
  const result = expect(searchByType(params, signal())).rejects.toBeInstanceOf(SearchBlockedError);

  await vi.advanceTimersByTimeAsync(60_000);
  await result;
  expect(mocks.search).toHaveBeenCalledTimes(2);
});

test("HTTP 412 直接按被拦截处理，其他错误原样抛出", async () => {
  const http = (status: number) =>
    new AxiosError("fail", undefined, undefined, undefined, { status } as unknown as AxiosResponse);
  mocks.search.mockRejectedValueOnce(http(412)).mockRejectedValueOnce(http(500));

  await expect(searchByType(params, signal())).rejects.toBeInstanceOf(SearchBlockedError);
  await expect(searchByType(params, signal())).rejects.toMatchObject({ response: { status: 500 } });
  expect(mocks.search).toHaveBeenCalledTimes(2);
});

test("没有结果不等于被拦截", async () => {
  const empty = { code: 0, data: { result: [], numResults: 0 } };
  mocks.search.mockResolvedValue(empty);

  await expect(searchByType(params, signal())).resolves.toBe(empty);
  expect(mocks.search).toHaveBeenCalledTimes(1);
});

test.each([
  ["视频", VideoList],
  ["用户", UserList],
])("%s搜索被拦截时说明原因，不显示空列表", async (_name, List) => {
  mocks.search.mockResolvedValue(blocked);
  await render(<List keyword="洛天依" getScrollElement={() => null} />);
  await wait(2000);

  expect(container.textContent).toContain("搜索被 B 站暂时拦截，未登录时更容易遇到");
  expect(container.textContent).not.toContain("暂无内容");
  expect(mocks.toast).not.toHaveBeenCalled();
});

test("点重试后重新搜索并显示结果", async () => {
  mocks.search.mockResolvedValue(blocked);
  await render(<VideoList keyword="洛天依" getScrollElement={() => null} />);
  await wait(2000);

  mocks.search.mockResolvedValue(found("勾指起誓"));
  await click("重试");
  expect(container.textContent).toContain("勾指起誓");
  expect(container.textContent).not.toContain("拦截");
});

test("登录成功后自动重新搜索，没登录就关掉窗口则不搜", async () => {
  mocks.search.mockResolvedValue(blocked);
  await render(<VideoList keyword="洛天依" getScrollElement={() => null} />);
  await wait(2000);

  await click("登录");
  await click("关闭登录窗口");
  expect(mocks.search).toHaveBeenCalledTimes(2);

  mocks.search.mockResolvedValue(found("勾指起誓"));
  await click("登录");
  await act(async () => useUser.setState({ user: { isLogin: true } as never }));
  await click("关闭登录窗口");
  expect(container.textContent).toContain("勾指起誓");
});

test("已登录时不再建议登录", async () => {
  useUser.setState({ user: { isLogin: true } as never });
  mocks.search.mockResolvedValue(blocked);
  await render(<VideoList keyword="洛天依" getScrollElement={() => null} />);
  await wait(2000);

  expect(container.textContent).toContain("请过一会儿重试");
  expect(Array.from(container.querySelectorAll("button"), button => button.textContent)).not.toContain("登录");
});

test("等待重试时换了关键词，旧搜索不再请求，也不会盖掉新结果", async () => {
  mocks.search.mockImplementation(async ({ keyword }: { keyword: string }) =>
    keyword === "旧" ? blocked : found("新结果"),
  );
  await render(<VideoList keyword="旧" getScrollElement={() => null} />);
  await render(<VideoList keyword="新" getScrollElement={() => null} />);
  await wait(5000);

  expect(mocks.search.mock.calls.map(([query]) => query.keyword)).toEqual(["旧", "新"]);
  expect(container.textContent).toContain("新结果");
  expect(mocks.toast).not.toHaveBeenCalled();
});

test("旧搜索比新搜索晚返回时，不会盖掉新结果", async () => {
  let finishOld!: (response: unknown) => void;
  mocks.search.mockReturnValueOnce(new Promise(resolve => (finishOld = resolve))).mockResolvedValue(found("新结果"));
  await render(<VideoList keyword="旧" getScrollElement={() => null} />);
  await render(<VideoList keyword="新" getScrollElement={() => null} />);
  await act(async () => finishOld(found("旧结果")));

  expect(container.textContent).toContain("新结果");
  expect(container.textContent).not.toContain("旧结果");
});

test("翻页被拦截时保留已有结果并停止自动翻页，重试后接着加载这一页", async () => {
  const fetchPage = vi.fn(async (page: number) => ({ items: [`第${page}页`], total: 3 }));
  let state!: ReturnType<typeof useSearchList<string>>;
  const Probe = () => {
    state = useSearchList(fetchPage);
    return null;
  };
  await render(<Probe />);
  expect(state).toMatchObject({ list: ["第1页"], hasMore: true });

  fetchPage.mockRejectedValueOnce(new SearchBlockedError());
  await act(() => state.loadMore());
  expect(state).toMatchObject({ list: ["第1页"], hasMore: false, blocked: true, loadingMore: false });

  await act(async () => state.retry());
  expect(state).toMatchObject({ list: ["第1页", "第2页"], hasMore: true, blocked: false });
  expect(fetchPage.mock.calls.map(([page]) => page)).toEqual([1, 2, 2]);
});
