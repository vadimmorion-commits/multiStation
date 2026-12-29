// Логика экрана «Чаты»: загрузка и опрос сообщений, отправка и действия над сообщениями и чатами.
// Каждое действие (правка, удаление, закрепление, реакция, избранное, очистка) сразу меняет экран и отправляет запрос
// на узел; при ошибке экран откатывается и показывается спокойное сообщение. Опрос не затирает сообщения,
// над которыми прямо сейчас идёт запрос, и не принимает ответы, начатые до последнего действия.
import { useEffect, useRef } from 'react';
import type { Dispatch, SetStateAction } from 'react';
import * as api from '../api';
import { tr } from '../i18n';
import type { ChatMessage, ChatThread, Lang, NetworkDevice } from '../types';
import { notifyError, ToastKind } from './notify';
import { localDateKey } from './dates';
import { chatTitle } from './chatLabels';

const isLocalChat = (id: string) => id.startsWith('chat-');
const isLocalMessage = (id: string) => id.startsWith('m-');

interface Params {
  chats: ChatThread[];
  setChats: Dispatch<SetStateAction<ChatThread[]>>;
  activeChatId: string;
  setActiveChatId: (id: string) => void;
  myDeviceId: string | null;
  selfName: string;
  devices: NetworkDevice[];
  section: string;
  /** Id чата, переписка которого видна на экране; пусто, если её нет (на телефоне открыт только список чатов). */
  threadOnScreenId: string;
  lang: Lang;
  notify: (msg: string, kind?: ToastKind) => void;
  /** Заметка сохранена: приложению нужно обновить список заметок. */
  onNoteSaved: () => void;
}

export type SendReply = { id?: string; senderName: string; preview: string; senderMine?: boolean };

export function useChatActions(p: Params) {
  const { setChats, setActiveChatId, myDeviceId, section, lang } = p;

  // Свежие значения для таймеров и обработчиков, которые живут дольше одного рендера.
  const chatsRef = useRef(p.chats);
  chatsRef.current = p.chats;
  const activeRef = useRef(p.activeChatId);
  activeRef.current = p.activeChatId;
  const devicesRef = useRef(p.devices);
  devicesRef.current = p.devices;
  const notifyRef = useRef(p.notify);
  notifyRef.current = p.notify;

  const pendingMsgIdsRef = useRef<Set<string>>(new Set());
  const opMsgRef = useRef<Map<string, number>>(new Map());
  const opChatRef = useRef<Set<string>>(new Set());
  const removingChatRef = useRef<Set<string>>(new Set());
  const readingRef = useRef<Set<string>>(new Set());
  /** Уже отправленные сообщения, которых может ещё не быть в ответе опроса, начатого до отправки: id -> время. */
  const optimisticServerRef = useRef<Map<string, number>>(new Map());
  const epochRef = useRef(0);

  const t = (key: string) => tr(lang, key);

  const beginMsgOp = (id: string) => {
    opMsgRef.current.set(id, (opMsgRef.current.get(id) || 0) + 1);
    epochRef.current += 1;
  };
  const endMsgOp = (id: string) => {
    const n = (opMsgRef.current.get(id) || 1) - 1;
    if (n <= 0) opMsgRef.current.delete(id);
    else opMsgRef.current.set(id, n);
    epochRef.current += 1;
  };

  const patchChat = (chatId: string, fn: (c: ChatThread) => ChatThread) =>
    setChats((prev) => prev.map((c) => (c.id === chatId ? fn(c) : c)));

  const patchMessage = (chatId: string, msgId: string, fn: (m: ChatMessage) => ChatMessage) =>
    patchChat(chatId, (c) => ({ ...c, messages: c.messages.map((m) => (m.id === msgId ? fn(m) : m)) }));

  const findMessage = (chatId: string, msgId: string) =>
    chatsRef.current.find((c) => c.id === chatId)?.messages.find((m) => m.id === msgId);

  /** Вернуть сообщение в прежнее состояние (если его убрали из списка, вставить на старое место). */
  const restoreMessage = (chatId: string, snap: ChatMessage, index: number) =>
    patchChat(chatId, (c) => {
      if (c.messages.some((m) => m.id === snap.id)) {
        return { ...c, messages: c.messages.map((m) => (m.id === snap.id ? snap : m)) };
      }
      const list = c.messages.slice();
      list.splice(Math.max(0, Math.min(index, list.length)), 0, snap);
      return { ...c, messages: list };
    });

  const setMessageStatus = (chatId: string, msgId: string, status: ChatMessage['status']) =>
    patchMessage(chatId, msgId, (m) => ({ ...m, status }));

  // ---------- загрузка ----------

  const refreshMessages = (chatId: string): Promise<void> => {
    if (!myDeviceId || !chatId || isLocalChat(chatId)) return Promise.resolve();
    const names: Record<string, string> = {};
    devicesRef.current.forEach((d) => {
      names[d.id] = d.alias || d.name;
    });
    const epoch = epochRef.current;
    return api
      .fetchMessagesFull(chatId, myDeviceId, names)
      .then(({ messages }) => {
        // Пока шло действие пользователя, ответ мог устареть: его результат подтянет отдельное обновление.
        if (epoch !== epochRef.current) return;
        setChats((prev) =>
          prev.map((c) => {
            if (c.id !== chatId) return c;
            const serverIds = new Set((messages as ChatMessage[]).map((m) => m.id));
            const known = new Set(c.messages.map((m) => m.id));
            // Серверные свои сообщения, которых экран ещё не знал: кандидаты на «это то самое отправленное».
            const fresh = (messages as ChatMessage[]).filter((m) => m.isMe && !known.has(m.id));
            const claimed = new Set<string>();
            const now = Date.now();
            // Локальные неотправленные сообщения (в пути или с ошибкой) не теряем, но и не дублируем,
            // если опрос успел принести то же сообщение раньше, чем пришёл ответ на POST.
            const keep = c.messages.filter((m) => {
              if (!isLocalMessage(m.id)) {
                const promotedAt = optimisticServerRef.current.get(m.id);
                if (promotedAt === undefined) return false;
                if (serverIds.has(m.id)) {
                  optimisticServerRef.current.delete(m.id);
                  return false;
                }
                // Узел уже принял сообщение, но в этом (возможно, более раннем) ответе его ещё нет: не мигаем.
                if (now - promotedAt < 30000) return true;
                optimisticServerRef.current.delete(m.id);
                return false;
              }
              if (!(m.status === 'failed' || pendingMsgIdsRef.current.has(m.id))) return false;
              if (m.status === 'failed') return true;
              // Запасное сопоставление по тексту и времени, пока ответ POST не пришёл.
              const twin = fresh.find(
                (f) => !claimed.has(f.id) && f.text === m.text && Math.abs((f.createdMs ?? 0) - (m.createdMs ?? 0)) < 60000
              );
              if (twin) {
                claimed.add(twin.id);
                return false;
              }
              return true;
            });
            const merged: ChatMessage[] = [];
            for (const m of messages as ChatMessage[]) {
              if (opMsgRef.current.has(m.id)) {
                // Над сообщением идёт действие: остаётся локальная версия (или ничего, если его убрали).
                const local = c.messages.find((x) => x.id === m.id);
                if (local) merged.push(local);
                continue;
              }
              merged.push(m);
            }
            return { ...c, messages: [...merged, ...keep], loaded: true };
          })
        );
      })
      .catch(() => {});
  };

  const refreshChatList = (): Promise<void> => {
    if (!myDeviceId) return Promise.resolve();
    const epoch = epochRef.current;
    return api
      .fetchChatList()
      .then((list: ChatThread[]) => {
        if (epoch !== epochRef.current) return;
        const visible = list.filter((c) => !removingChatRef.current.has(c.id));
        const ids = new Set(visible.map((c) => c.id));
        const before = chatsRef.current;
        const active = activeRef.current;
        if (active && !isLocalChat(active) && !ids.has(active) && before.some((c) => c.id === active)) {
          setActiveChatId(visible[0]?.id ?? '');
          notifyRef.current(tr(lang, 'chat_removed_elsewhere'), 'info');
        }
        setChats((prev) => {
          const next = visible.map((sc) => {
            const old = prev.find((x) => x.id === sc.id);
            if (!old) return sc;
            return {
              ...old,
              title: sc.title,
              kind: sc.kind,
              lastTime: sc.lastTime,
              lastBody: sc.lastBody,
              lastSender: sc.lastSender,
              lastDeleted: sc.lastDeleted,
              canModerate: sc.canModerate,
              canDelete: sc.canDelete,
              untitled: sc.untitled,
              muteSupported: sc.muteSupported && old.muteSupported !== false,
              // Заглушка меняется только этим устройством: пока идёт наш запрос, не затираем её ответом списка.
              muted: opChatRef.current.has(sc.id) ? old.muted : sc.muted,
              mutedUntil: opChatRef.current.has(sc.id) ? old.mutedUntil : sc.mutedUntil,
              unread: readingRef.current.has(sc.id) ? 0 : sc.unread,
              pinnedMessageId: opChatRef.current.has(sc.id) ? old.pinnedMessageId : sc.pinnedMessageId,
            };
          });
          const locals = prev.filter((x) => isLocalChat(x.id) && !ids.has(x.id));
          return [...next, ...locals];
        });
      })
      .catch(() => {});
  };

  // ---------- прочитано ----------

  const markRead = (chatId: string) => {
    const chat = chatsRef.current.find((c) => c.id === chatId);
    if (!chat) return;
    const hadUnread = chat.unread > 0;
    patchChat(chatId, (c) => ({ ...c, unread: 0, missedCalls: 0 }));
    if (!hadUnread || isLocalChat(chatId) || readingRef.current.has(chatId)) return;
    readingRef.current.add(chatId);
    api
      .markChatRead(chatId)
      .catch(() => {})
      .finally(() => readingRef.current.delete(chatId));
  };

  const markAllRead = () => {
    chatsRef.current.forEach((c) => {
      if (c.unread > 0) markRead(c.id);
    });
    setChats((prev) => prev.map((c) => ({ ...c, unread: 0, missedCalls: 0 })));
  };

  // Открытый чат на экране «Чаты»: всё входящее считается прочитанным (одно событие на чат).
  // Сверяем именно id: после скрытия чата активным становится соседний, но его переписку ещё никто не открыл.
  const activeUnread = p.chats.find((c) => c.id === p.activeChatId)?.unread ?? 0;
  useEffect(() => {
    if (section !== 'chats' || !p.activeChatId || p.threadOnScreenId !== p.activeChatId || activeUnread <= 0) return;
    if (document.visibilityState !== 'visible') return;
    markRead(p.activeChatId);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [section, p.threadOnScreenId, p.activeChatId, activeUnread]);

  // Сообщения активного чата: загрузка при выборе, затем опрос; список чатов обновляется и вне экрана «Чаты».
  useEffect(() => {
    refreshMessages(p.activeChatId);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [p.activeChatId, myDeviceId]);

  useEffect(() => {
    if (!myDeviceId) return;
    const onChats = section === 'chats';
    const tick = () => {
      if (document.visibilityState !== 'visible') return;
      refreshChatList();
      if (onChats && activeRef.current) refreshMessages(activeRef.current);
    };
    if (onChats) tick();
    const timer = window.setInterval(tick, onChats ? 3000 : 15000);
    // Вернулись к приложению: сразу обменяться с семьёй и перечитать.
    const onVisible = () => {
      if (document.visibilityState !== 'visible') return;
      api.syncNudge().catch(() => {});
      tick();
    };
    document.addEventListener('visibilitychange', onVisible);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', onVisible);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [section, myDeviceId]);

  // ---------- отправка ----------

  type SendOpts = { replyTo?: string | null; forwardedFrom?: string | null; attachment?: ChatMessage['attachment'] };

  // Статус определяется ответом узла; при ошибке сообщение помечается «не отправлено» и остаётся для повтора.
  const deliverMessage = (chatId: string, msgId: string, text: string, opts?: SendOpts) => {
    pendingMsgIdsRef.current.add(msgId);
    api
      .sendMessage(chatId, text, opts)
      .then((res) => {
        // Ответ узла содержит message_id: сразу заменяем им локальный черновик, не дожидаясь следующего опроса,
        // чтобы с только что отправленным сообщением можно было работать даже при медленной сети.
        const serverId = res && res.message_id ? String(res.message_id) : '';
        if (serverId) {
          const hadLocal = chatsRef.current.some((c) => c.id === chatId && c.messages.some((m) => m.id === msgId));
          if (hadLocal) {
            optimisticServerRef.current.set(serverId, Date.now());
            setChats((prev) =>
              prev.map((c) =>
                c.id === chatId && c.messages.some((m) => m.id === msgId)
                  ? { ...c, messages: c.messages.map((m) => (m.id === msgId ? { ...m, id: serverId } : m)) }
                  : c
              )
            );
          }
        }
        pendingMsgIdsRef.current.delete(msgId);
        return refreshMessages(chatId).then(refreshChatList);
      })
      .catch((e: any) => {
        pendingMsgIdsRef.current.delete(msgId);
        setMessageStatus(chatId, msgId, 'failed');
        notifyError(e, 'send');
        const code = e && e.code;
        if (code === 'chat_deleted' || code === 'chat_not_found') refreshChatList();
      });
  };

  const retryMessage = (chatId: string, msgId: string) => {
    const msg = findMessage(chatId, msgId);
    if (!msg) return;
    setMessageStatus(chatId, msgId, 'queued');
    deliverMessage(chatId, msgId, msg.text, { replyTo: msg.replyTo?.id, forwardedFrom: msg.forwardedFrom, attachment: msg.attachment });
  };

  const sendMessage = (
    chatId: string,
    text: string,
    replyTo?: SendReply,
    attachment?: ChatMessage['attachment']
  ) => {
    const real = !isLocalChat(chatId);
    const now = new Date();
    const time = `${String(now.getHours()).padStart(2, '0')}:${String(now.getMinutes()).padStart(2, '0')}`;
    const msgId = `m-${Date.now()}`;
    if (real) deliverMessage(chatId, msgId, text, { replyTo: replyTo?.id || null, attachment });
    patchChat(chatId, (c) => ({
      ...c,
      lastTime: time,
      messages: [
        ...c.messages,
        {
          id: msgId,
          senderId: 'me',
          senderName: '',
          isMe: true,
          text,
          time,
          dateGroup: localDateKey(now),
          status: real ? 'queued' : 'sent',
          replyTo,
          attachment,
          reactions: [],
          createdMs: now.getTime(),
        },
      ],
    }));
  };

  /** Возвращает id созданного (и ставшего активным) чата; пустая строка — создать не удалось. */
  const createChat = (title: string, members: string[] = []): Promise<string> =>
    api
      .createChat(title, members)
      .then((id) =>
        api.fetchChatList().then((list: ChatThread[]) => {
          setChats((prev) => {
            const merged = list.map((sc) => {
              const old = prev.find((x) => x.id === sc.id);
              return old ? { ...old, ...sc, messages: old.messages, loaded: old.loaded } : sc;
            });
            return [...merged, ...prev.filter((x) => isLocalChat(x.id))];
          });
          const target = (id && list.find((c) => c.id === id)) || list[0];
          if (target) setActiveChatId(target.id);
          notifyRef.current(lang === 'ru' ? `Чат «${title}» создан` : `Chat "${title}" created`);
          return target?.id ?? '';
        })
      )
      .catch((e: any) => {
        notifyError(e, 'add');
        return '';
      });

  // ---------- действия над сообщениями ----------

  const editMessage = (chatId: string, msgId: string, newText: string) => {
    const snap = findMessage(chatId, msgId);
    if (!snap || snap.text === newText) return;
    if (isLocalChat(chatId) || isLocalMessage(msgId)) {
      patchMessage(chatId, msgId, (m) => ({ ...m, text: newText, edited: true }));
      return;
    }
    beginMsgOp(msgId);
    patchMessage(chatId, msgId, (m) => ({ ...m, text: newText, edited: true, editedAt: new Date().toISOString() }));
    api
      .editMessage(msgId, newText)
      .then(() => notifyRef.current(t('chat_edit_saved')))
      .catch((e: any) => {
        patchMessage(chatId, msgId, () => snap);
        notifyError(e, 'save');
      })
      .finally(() => {
        endMsgOp(msgId);
        refreshMessages(chatId).then(refreshChatList);
      });
  };

  /** scope «me» убирает у себя, «all» оставляет серую строку «Сообщение удалено» у всех. */
  const deleteMessage = (chatId: string, msgId: string, scope: api.ChatScope, undo = false) => {
    const chat = chatsRef.current.find((c) => c.id === chatId);
    const index = chat ? chat.messages.findIndex((m) => m.id === msgId) : -1;
    const snap = index >= 0 ? chat!.messages[index] : undefined;
    if (!snap) return;
    if (isLocalChat(chatId) || isLocalMessage(msgId)) {
      // Сообщение ещё не ушло на узел (или не отправилось): убираем его только с экрана.
      pendingMsgIdsRef.current.delete(msgId);
      patchChat(chatId, (c) => ({ ...c, messages: c.messages.filter((m) => m.id !== msgId) }));
      return;
    }
    const wasPinned = chat?.pinnedMessageId === msgId;
    beginMsgOp(msgId);
    if (scope === 'me') {
      patchChat(chatId, (c) => ({ ...c, messages: c.messages.filter((m) => m.id !== msgId) }));
    } else {
      patchMessage(chatId, msgId, (m) => ({
        ...m,
        deleted: true,
        text: '',
        reactions: [],
        edited: false,
        attachment: undefined,
        starred: false,
      }));
    }
    if (wasPinned) patchChat(chatId, (c) => ({ ...c, pinnedMessageId: undefined }));
    api
      .deleteMessage(msgId, scope)
      .then(() =>
        notifyRef.current(undo ? t('chat_undo_done') : t(scope === 'me' ? 'chat_del_done_me' : 'chat_del_done_all'))
      )
      .catch((e: any) => {
        restoreMessage(chatId, snap, index);
        if (wasPinned) patchChat(chatId, (c) => ({ ...c, pinnedMessageId: msgId }));
        notifyError(e, 'delete');
      })
      .finally(() => {
        endMsgOp(msgId);
        refreshMessages(chatId).then(refreshChatList);
      });
  };

  /** Одна реакция на человека: повторный выбор той же снимает её, другая заменяет прежнюю. */
  const toggleReaction = (chatId: string, msgId: string, emoji: string) => {
    const snap = findMessage(chatId, msgId);
    if (!snap) return;
    const mine = snap.reactions.find((r) => r.reacted)?.label;
    const next = mine === emoji ? null : emoji;
    const apply = (m: ChatMessage): ChatMessage => {
      let list = m.reactions.map((r) => (r.reacted ? { ...r, reacted: false, count: r.count - 1 } : r));
      if (next) {
        const hit = list.find((r) => r.label === next);
        list = hit
          ? list.map((r) => (r.label === next ? { ...r, reacted: true, count: r.count + 1 } : r))
          : [...list, { label: next, count: 1, reacted: true }];
      }
      return { ...m, reactions: list.filter((r) => r.count > 0) };
    };
    patchMessage(chatId, msgId, apply);
    if (isLocalChat(chatId) || isLocalMessage(msgId)) return;
    beginMsgOp(msgId);
    api
      .setReaction(msgId, next)
      .catch((e: any) => {
        patchMessage(chatId, msgId, (m) => ({ ...m, reactions: snap.reactions }));
        notifyError(e, 'save');
      })
      .finally(() => {
        endMsgOp(msgId);
        refreshMessages(chatId);
      });
  };

  const toggleStar = (chatId: string, msgId: string, starred: boolean): Promise<boolean> => {
    const snap = findMessage(chatId, msgId);
    if (snap) patchMessage(chatId, msgId, (m) => ({ ...m, starred }));
    if (isLocalChat(chatId) || isLocalMessage(msgId)) return Promise.resolve(true);
    beginMsgOp(msgId);
    return api
      .starMessage(msgId, starred)
      .then(() => {
        notifyRef.current(t(starred ? 'chat_star_on' : 'chat_star_off'));
        return true;
      })
      .catch((e: any) => {
        if (snap) patchMessage(chatId, msgId, (m) => ({ ...m, starred: snap.starred }));
        notifyError(e, 'save');
        return false;
      })
      .finally(() => {
        endMsgOp(msgId);
        refreshMessages(chatId);
      });
  };

  /** Закрепление общее на чат: повторное нажатие на закреплённое открепляет его. */
  const togglePin = (chatId: string, msgId: string) => {
    const chat = chatsRef.current.find((c) => c.id === chatId);
    if (!chat) return;
    const prevPinned = chat.pinnedMessageId;
    const target = prevPinned === msgId ? null : msgId;
    patchChat(chatId, (c) => ({ ...c, pinnedMessageId: target ?? undefined }));
    if (isLocalChat(chatId)) return;
    opChatRef.current.add(chatId);
    epochRef.current += 1;
    api
      .pinMessage(chatId, target)
      .catch((e: any) => {
        patchChat(chatId, (c) => ({ ...c, pinnedMessageId: prevPinned }));
        notifyError(e, 'save');
      })
      .finally(() => {
        opChatRef.current.delete(chatId);
        epochRef.current += 1;
        refreshChatList();
      });
  };

  const forwardMessage = (msg: ChatMessage, targetChatId: string) => {
    const target = chatsRef.current.find((c) => c.id === targetChatId);
    if (!target || isLocalChat(targetChatId)) return;
    const from = msg.forwardedFrom || (msg.isMe ? p.selfName : msg.senderName);
    api
      .sendMessage(targetChatId, msg.text, { forwardedFrom: from, attachment: msg.attachment })
      .then(() => {
        notifyRef.current(t('chat_fwd_done').replace('{name}', chatTitle(target, lang)));
        refreshChatList();
        if (target.loaded || activeRef.current === targetChatId) refreshMessages(targetChatId);
      })
      .catch((e: any) => notifyError(e, 'send'));
  };

  const saveToNotes = (chatTitle: string, msg: ChatMessage) => {
    const title = `${chatTitle}: ${msg.isMe ? p.selfName : msg.senderName}`;
    api
      .saveNote(null, title, msg.text)
      .then(() => {
        notifyRef.current(t('chat_note_saved'));
        p.onNoteSaved();
      })
      .catch((e: any) => notifyError(e, 'save'));
  };

  // ---------- действия над чатом ----------

  const clearChat = (chatId: string, scope: api.ChatScope) => {
    const chat = chatsRef.current.find((c) => c.id === chatId);
    if (!chat) return;
    const snap = chat;
    if (isLocalChat(chatId)) {
      patchChat(chatId, (c) => ({ ...c, messages: [], pinnedMessageId: undefined }));
      return;
    }
    opChatRef.current.add(chatId);
    epochRef.current += 1;
    patchChat(chatId, (c) => ({ ...c, messages: [], pinnedMessageId: undefined, lastBody: '', lastDeleted: false }));
    api
      .clearChat(chatId, scope)
      .then(() => notifyRef.current(t(scope === 'me' ? 'chat_clear_done_me' : 'chat_clear_done_all')))
      .catch((e: any) => {
        patchChat(chatId, (c) => ({
          ...c,
          messages: snap.messages,
          pinnedMessageId: snap.pinnedMessageId,
          lastBody: snap.lastBody,
          lastDeleted: snap.lastDeleted,
        }));
        notifyError(e, 'delete');
      })
      .finally(() => {
        opChatRef.current.delete(chatId);
        epochRef.current += 1;
        refreshMessages(chatId).then(refreshChatList);
      });
  };

  /** «me» скрывает чат у себя (вернётся с новым сообщением), «all» удаляет его у всех. */
  const deleteChat = (chatId: string, scope: api.ChatScope) => {
    const list = chatsRef.current;
    const index = list.findIndex((c) => c.id === chatId);
    if (index < 0) return;
    const snap = list[index];
    const neighbour = list[index + 1] || list[index - 1];
    const wasActive = activeRef.current === chatId;
    removingChatRef.current.add(chatId);
    epochRef.current += 1;
    setChats((prev) => prev.filter((c) => c.id !== chatId));
    if (wasActive) setActiveChatId(neighbour?.id ?? '');
    if (isLocalChat(chatId)) {
      removingChatRef.current.delete(chatId);
      return;
    }
    api
      .deleteChat(chatId, scope)
      .then(() => notifyRef.current(t(scope === 'me' ? 'chat_hide_done' : 'chat_delete_all_done')))
      .catch((e: any) => {
        setChats((prev) => {
          if (prev.some((c) => c.id === chatId)) return prev;
          const next = prev.slice();
          next.splice(Math.min(index, next.length), 0, snap);
          return next;
        });
        if (wasActive) setActiveChatId(chatId);
        notifyError(e, 'delete');
      })
      .finally(() => {
        removingChatRef.current.delete(chatId);
        epochRef.current += 1;
        refreshChatList();
      });
  };

  /** Заглушить чат (until — время окончания, мс) или вернуть звук. Меняет экран сразу, при ошибке откатывает. */
  const muteChat = (chatId: string, muted: boolean, untilMs?: number) => {
    const chat = chatsRef.current.find((c) => c.id === chatId);
    if (!chat || isLocalChat(chatId)) return;
    const prev = { muted: chat.muted, mutedUntil: chat.mutedUntil };
    opChatRef.current.add(chatId);
    patchChat(chatId, (c) => ({ ...c, muted, mutedUntil: muted ? untilMs : undefined }));
    api
      .setChatMute(chatId, muted, muted && untilMs ? new Date(untilMs).toISOString() : undefined)
      .then(() => {
        notifyRef.current(t(muted ? 'chat_mute_done' : 'chat_unmute_done'));
      })
      .catch((e: any) => {
        patchChat(chatId, (c) => ({ ...c, ...prev }));
        const status = e && e.status;
        const code = e && e.code;
        if (code === 'chat_deleted' || code === 'chat_not_found') {
          refreshChatList();
        } else if (status === 404 || status === 405) {
          // Узел ещё не умеет заглушать чаты: прячем кнопку.
          setChats((all) => all.map((c) => ({ ...c, muteSupported: false })));
          notifyRef.current(t('chat_mute_unavailable'), 'info');
        } else {
          notifyError(e, 'save');
        }
      })
      .finally(() => {
        opChatRef.current.delete(chatId);
        epochRef.current += 1;
      });
  };

  return {
    muteChat,
    refreshMessages,
    refreshChatList,
    markRead,
    markAllRead,
    retryMessage,
    sendMessage,
    createChat,
    editMessage,
    deleteMessage,
    toggleReaction,
    toggleStar,
    togglePin,
    forwardMessage,
    saveToNotes,
    clearChat,
    deleteChat,
  };
}
