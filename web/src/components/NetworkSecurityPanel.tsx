import React, { useCallback, useEffect, useState } from 'react';
import { nodeApi, Lang } from '../api';

/** Безопасность связи между узлами: TLS, лимит «стуков», чёрный список. */
export const NetworkSecurityPanel: React.FC<{ lang: Lang; onNotify: (m: string) => void }> = ({ lang, onNotify }) => {
  const ru = lang === 'ru';
  const [tls, setTls] = useState<any>(null);
  const [reach, setReach] = useState<any>(null);
  const [tunnel, setTunnel] = useState<any>(null);
  const [limit, setLimit] = useState<number>(5);
  const [blocked, setBlocked] = useState<any[]>([]);
  const [knocks, setKnocks] = useState<any[]>([]);
  const [source, setSource] = useState('');
  const [relayUrl, setRelayUrl] = useState('');

  const load = useCallback(() => {
    nodeApi('/api/security/tls').then(setTls).catch(() => {});
    nodeApi('/api/reach').then(setReach).catch(() => {});
    nodeApi('/api/tunnel').then(setTunnel).catch(() => {});
    nodeApi('/api/security/knock-limit').then((r) => setLimit(r.max_knock_attempts)).catch(() => {});
    nodeApi('/api/security/blacklist').then((r) => setBlocked(r.items || [])).catch(() => {});
    nodeApi('/api/security/knocks').then((r) => setKnocks(r.items || [])).catch(() => {});
  }, []);
  useEffect(load, [load]);

  const act = (p: Promise<any>, ok: string) =>
    p.then(() => {
      onNotify(ok);
      load();
    }).catch((e) => onNotify(String(e.message || e)));

  return (
    <section className="ms-card p-6 space-y-4" data-testid="network-security">
      <h2 className="text-sm font-semibold text-[var(--text-primary)]">
        {ru ? 'Безопасность связи между устройствами' : 'Device-to-device security'}
      </h2>

      {tls && (
        <div className="space-y-1">
          <label className="flex items-center gap-2 text-sm text-[var(--text-primary)]">
            <input
              type="checkbox"
              checked={!!tls.enabled}
              onChange={(e) =>
                act(
                  nodeApi('/api/security/tls', 'POST', { enabled: e.target.checked }),
                  ru ? 'Сохранено. TLS вступит в силу после перезапуска узла' : 'Saved. TLS applies after the node restarts',
                )
              }
            />
            {ru ? 'Шифровать связь между узлами (TLS)' : 'Encrypt node-to-node traffic (TLS)'}
          </label>
          <p className="text-xs text-[var(--text-secondary)] break-all">
            {ru ? 'Отпечаток сертификата: ' : 'Certificate fingerprint: '}
            <span className="font-mono">{tls.fingerprint}</span>
          </p>
        </div>
      )}

      {reach && (
        <div className="space-y-1" data-testid="reach-panel">
          <label className="flex items-center gap-2 text-sm text-[var(--text-primary)]">
            <input
              type="checkbox"
              checked={!!reach.enabled}
              onChange={(e) =>
                act(
                  nodeApi('/api/reach', 'POST', { enabled: e.target.checked }),
                  e.target.checked
                    ? ru ? 'Проверяю доступ снаружи…' : 'Checking outside access…'
                    : ru ? 'Доступ снаружи выключен' : 'Outside access is off',
                )
              }
            />
            {ru ? 'Доступ снаружи без посредников (IPv6 и проброс порта на роутере)' : 'Reachable from outside without intermediaries (IPv6 and router port mapping)'}
          </label>
          <p className="text-xs text-[var(--text-secondary)]">
            {ru
              ? 'Узел сам откроет свой порт на роутере (UPnP), если роутер это позволяет. Так родственники смогут подключаться напрямую. Выключено по умолчанию.'
              : 'The node opens its own port on the router (UPnP) when allowed, so relatives can connect directly. Off by default.'}
          </p>
          {reach.enabled && (
            <div className="text-xs text-[var(--text-secondary)] space-y-0.5">
              <div>
                {ru ? 'Проброс порта: ' : 'Port mapping: '}
                <span className="text-[var(--text-primary)]">
                  {reach.upnp.state === 'mapped'
                    ? `${ru ? 'работает' : 'working'} (${reach.upnp.external})`
                    : reach.upnp.state === 'unknown'
                      ? ru ? 'проверяется' : 'checking'
                      : reach.upnp.detail || (ru ? 'не получилось' : 'failed')}
                </span>
              </div>
              <div>
                {ru ? 'Глобальный IPv6: ' : 'Global IPv6: '}
                <span className="font-mono text-[var(--text-primary)]">{reach.ipv6.length ? reach.ipv6.join(', ') : ru ? 'нет' : 'none'}</span>
              </div>
            </div>
          )}
        </div>
      )}

      {tunnel && (
        <div className="space-y-2" data-testid="tunnel-panel">
          <div className="text-xs font-medium text-[var(--text-primary)]">{ru ? 'Семейный посредник' : 'Family relay'}</div>
          <p className="text-xs text-[var(--text-secondary)]">
            {ru
              ? 'Если компьютер или телефон скрыт за роутером, родственники могут дозвониться до него через другое устройство вашей семьи с доступным адресом (например, сервер). Это устройство передаёт только запросы контактов.'
              : 'If a device is hidden behind a router, relatives can reach it through another family device with a reachable address (for example a server). That device only passes contact requests.'}
          </p>
          <label className="flex items-center gap-2 text-sm text-[var(--text-primary)]">
            <input
              type="checkbox"
              checked={!!tunnel.hub_enabled}
              onChange={(e) => act(nodeApi('/api/tunnel', 'POST', { hub: e.target.checked }), ru ? 'Сохранено' : 'Saved')}
            />
            {ru ? 'Это устройство — посредник для семьи (у него доступный адрес)' : 'This device is a relay for the family (it has a reachable address)'}
          </label>
          <label className="flex items-center gap-2 text-sm text-[var(--text-primary)]">
            <input
              type="checkbox"
              checked={!!tunnel.client_enabled}
              onChange={(e) => act(nodeApi('/api/tunnel', 'POST', { client: e.target.checked }), ru ? 'Сохранено' : 'Saved')}
            />
            {ru ? 'Подключаться к посреднику семьи (я за роутером)' : 'Connect to the family relay (I am behind a router)'}
          </label>
          {tunnel.client_enabled && (
            <p className="text-xs text-[var(--text-secondary)]">
              {tunnel.connected_hubs.length > 0
                ? `${ru ? 'Подключено к посреднику: ' : 'Connected to relay: '}${tunnel.connected_hubs.map((h: any) => h.address).join(', ')}`
                : ru ? 'Посредник пока не найден среди устройств семьи.' : 'No family relay found yet.'}
            </p>
          )}
          <div className="space-y-1" data-testid="relay-urls">
            <div className="text-xs text-[var(--text-primary)]">
              {ru ? 'Внешний посредник (последняя ступень, например Cloudflare Worker):' : 'External relay (last resort, e.g. a Cloudflare Worker):'}
            </div>
            {(tunnel.relays || []).map((u: string) => (
              <div key={u} className="flex items-center justify-between gap-2 text-xs">
                <span className="min-w-0 truncate font-mono">
                  {u}
                  {tunnel.connected_relays?.includes(u) && <span className="ml-2 text-[var(--text-secondary)]">{ru ? '· подключено' : '· connected'}</span>}
                </span>
                <button
                  type="button"
                  className="ms-btn-secondary text-xs"
                  onClick={() => act(nodeApi('/api/tunnel', 'POST', { relays: (tunnel.relays || []).filter((x: string) => x !== u) }), ru ? 'Удалено' : 'Removed')}
                >
                  {ru ? 'Убрать' : 'Remove'}
                </button>
              </div>
            ))}
            <form
              className="flex gap-2"
              onSubmit={(e) => {
                e.preventDefault();
                if (!relayUrl.trim()) return;
                act(nodeApi('/api/tunnel', 'POST', { relays: [...(tunnel.relays || []), relayUrl.trim()] }), ru ? 'Добавлено' : 'Added');
                setRelayUrl('');
              }}
            >
              <input className="ms-input flex-1" placeholder="https://…workers.dev" value={relayUrl} onChange={(e) => setRelayUrl(e.target.value)} />
              <button type="submit" className="ms-btn-secondary text-xs">{ru ? 'Добавить' : 'Add'}</button>
            </form>
          </div>
          {tunnel.hub_enabled && tunnel.hub_devices.length > 0 && (
            <p className="text-xs text-[var(--text-secondary)]">
              {ru ? 'Через это устройство подключены: ' : 'Connected through this device: '}
              {tunnel.hub_devices.map((d: any) => d.name).join(', ')}
            </p>
          )}
        </div>
      )}

      <label className="flex items-center gap-2 text-xs text-[var(--text-primary)]">
        {ru ? 'Блокировать источник после попыток входа:' : 'Block a source after attempts:'}
        <input
          type="number"
          min={1}
          max={100}
          className="ms-input w-20"
          value={limit}
          onChange={(e) => setLimit(Number(e.target.value))}
          onBlur={() => act(nodeApi('/api/security/knock-limit', 'PUT', { max_knock_attempts: limit }), ru ? 'Лимит сохранён' : 'Limit saved')}
        />
      </label>

      <div className="space-y-2">
        <div className="text-xs font-medium text-[var(--text-primary)]">{ru ? 'Чёрный список' : 'Blocklist'}</div>
        {blocked.length === 0 && <p className="text-xs text-[var(--text-secondary)]">{ru ? 'Пусто.' : 'Empty.'}</p>}
        {blocked.map((b) => (
          <div key={b.source} className="flex items-center justify-between gap-2 text-xs">
            <span className="min-w-0 truncate">
              <span className="font-mono text-[var(--text-primary)]">{b.source}</span>{' '}
              <span className="text-[var(--text-secondary)]">· {b.reason}</span>
            </span>
            <button
              type="button"
              className="ms-btn-secondary text-xs"
              onClick={() => act(nodeApi(`/api/security/blacklist/${encodeURIComponent(b.source)}`, 'DELETE'), ru ? 'Разблокировано' : 'Unblocked')}
            >
              {ru ? 'Разблокировать' : 'Unblock'}
            </button>
          </div>
        ))}
        <form
          className="flex gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (!source.trim()) return;
            act(nodeApi('/api/security/blacklist', 'POST', { source: source.trim(), reason: 'manual' }), ru ? 'Добавлено' : 'Added');
            setSource('');
          }}
        >
          <input className="ms-input flex-1" placeholder={ru ? 'IP-адрес или идентификатор' : 'IP address or id'} value={source} onChange={(e) => setSource(e.target.value)} />
          <button type="submit" className="ms-btn-secondary text-xs">{ru ? 'Заблокировать' : 'Block'}</button>
        </form>
      </div>

      {knocks.length > 0 && (
        <div className="space-y-1">
          <div className="text-xs font-medium text-[var(--text-primary)]">{ru ? 'Последние попытки' : 'Recent attempts'}</div>
          {knocks.slice(0, 8).map((k, i) => (
            <div key={i} className="text-xs text-[var(--text-secondary)]">
              {new Date(k.created_at * 1000).toLocaleString()} · <span className="font-mono">{k.source}</span> · {k.action}
            </div>
          ))}
        </div>
      )}
    </section>
  );
};
