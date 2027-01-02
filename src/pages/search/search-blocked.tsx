import React, { useState } from "react";

import { Button } from "@heroui/react";

import Empty from "@/components/empty";
import Login from "@/layout/navbar/login";
import { useUser } from "@/store/user";

interface Props {
  onRetry: () => void;
}

/** 搜索被 B 站拦截时的提示 */
const SearchBlocked = ({ onRetry }: Props) => {
  const isLogin = useUser(s => s.user?.isLogin);
  const [loginOpen, setLoginOpen] = useState(false);

  const handleLoginOpenChange = (open: boolean) => {
    setLoginOpen(open);
    if (!open && useUser.getState().user?.isLogin) onRetry();
  };

  return (
    <>
      <Empty
        title={
          <span className="flex flex-col items-center gap-4 text-center">
            <span>
              搜索被 B 站暂时拦截，
              {isLogin ? "请过一会儿重试" : "未登录时更容易遇到。可以登录后再搜，或过一会儿重试"}
            </span>
            <span className="flex gap-2">
              {!isLogin && (
                <Button size="sm" color="primary" className="text-white" onPress={() => setLoginOpen(true)}>
                  登录
                </Button>
              )}
              <Button size="sm" variant="flat" onPress={onRetry}>
                重试
              </Button>
            </span>
          </span>
        }
      />
      <Login isOpen={loginOpen} onOpenChange={handleLoginOpenChange} />
    </>
  );
};

export default SearchBlocked;
