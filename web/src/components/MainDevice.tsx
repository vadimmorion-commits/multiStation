import React, { useCallback, useEffect, useState } from 'react';
import * as api from '../api';
import { displayName, FamilyDevice } from '../lib/family';
import { ChatConfirmDialog } from './ChatConfirmDialog';
import { askProof, Proof } from './ProofDialog';

interface Props {
  lang: string;
  devices: FamilyDevice[];
  child: boolean;
  onNotify: (msg: string) => void;
  reload: () => void;
}

interface Ask {
  title: string;
  text: string;
  confirm: string;
  run: () => void;
}

/** Главное и запасное устройство семьи, код восстановления и сообщение о пропавшем устройстве. */
export const MainDevice: React.FC<Props> = ({ lang, devices, child, onNotify, reload }) => {
  const ru = lang === 'ru';
  const [own, setOwn] = useState<api.FamilyOwnership | null>(null);
  const [target, setTarget] = useState('');
  const [code, setCode] = useState('');
  const [newCode, setNewCode] = useState('');
  const [lost, setLost] = useState('');
  const [candidate, setCandidate] = useState('');
  const [ask, setAsk] = useState<Ask | null>(null);

  const load = useCallback(() => {
    api
      .fetchOwnership()
      .then(setOwn)
      .catch(() => {});
  }, []);
  useEffect(() => {
    load();
    const timer = window.setInterval(load, 10000);
    return () => window.clearInterval(timer);
  }, [load]);

  if (!own) return null;
  const isMain = own.me === own.owner_device_id;
  const isBackup = own.backup_device_id === own.me;
  const name = (id: string | null) => {
    const d = devices.find((x) => x.id === id);
    return d ? displayName(d) : ru ? 'не выбрано' : 'none';
  };
  const others = devices.filter((d) => d.status === 'active' && !d.isMe);
  const who = (id: string) => (id === own.me ? (ru ? 'это устройство' : 'this device') : name(id));
  const votesForMe = own.votes.filter((v) => v.to === own.me).length;
  const elected = own.votes_needed !== null && votesForMe >= own.votes_needed;
  const myVote = own.votes.find((v) => v.by === own.me);
  const takeoverAsk = () =>
    setAsk({
      title: ru ? 'Главное устройство потеряно или взломано?' : 'Is the main device lost or compromised?',
      text: ru
        ? 'Это устройство станет главным, прежнее будет отключено от семьи, ключи сменятся. Вернуть его можно только новым приглашением.'
        : 'This device becomes main, the old one is removed and keys are changed.',
      confirm: ru ? 'Стать главным' : 'Take over',
      run: () => act(true, (p) => api.takeoverFamily('', p), ru ? 'Это устройство теперь главное' : 'This device is now main'),
    });

  const act = async (proofNeeded: boolean, run: (proof: Record<string, string>) => Promise<unknown>, done: string) => {
    const proof: Proof | null = proofNeeded ? await askProof() : {};
    if (!proof) return;
    try {
      await run(proof as Record<string, string>);
      if (done) onNotify(done);
      load();
      reload();
    } catch (e: any) {
      onNotify(String(e?.message || e));
    }
  };

  const picker = (value: string, onChange: (v: string) => void, label: string, testId: string) => (
    <select className="ms-input text-xs" aria-label={label} data-testid={testId} value={value} onChange={(e) => onChange(e.target.value)}>
      <option value="">{label}</option>
      {others.map((d) => (
        <option key={d.id} value={d.id}>
          {displayName(d)}
        </option>
      ))}
    </select>
  );

  return (
    <div className="ms-card p-4 space-y-3 text-xs" data-testid="main-device">
      <div className="font-semibold text-[var(--text-primary)]">{ru ? 'Главное устройство' : 'Main device'}</div>
      <p className="text-[var(--text-secondary)]" data-testid="main-device-now">
        {ru ? 'Главное: ' : 'Main: '}
        {isMain ? (ru ? 'это устройство' : 'this device') : name(own.owner_device_id)}
        {' · '}
        {ru ? 'запасное: ' : 'backup: '}
        {isBackup ? (ru ? 'это устройство' : 'this device') : name(own.backup_device_id)}
      </p>

      {isMain && !child && (
        <>
          {own.unconfirmed.map((id) => (
            <div key={id} className="space-y-1" data-testid="main-unconfirmed">
              <p className="text-[var(--status-warn)]">
                {ru
                  ? `«${name(id)}» было детским и теперь называет себя взрослым. Пока вы это не подтвердите, оно не голосует и не может стать главным.`
                  : `"${name(id)}" was a child device and now says it is an adult one. Until you confirm, it cannot vote or become main.`}
              </p>
              <button
                type="button"
                className="ms-btn-secondary text-xs min-h-9"
                data-testid="main-confirm-adult"
                onClick={() => act(true, (p) => api.confirmAdultDevice(id, p), ru ? 'Подтверждено' : 'Confirmed')}
              >
                {ru ? 'Да, им пользуется взрослый' : 'Yes, an adult uses it'}
              </button>
            </div>
          ))}
          {own.outdated.length > 0 && (
            <p className="text-[var(--status-warn)]">
              {(ru ? 'Сначала обновите и подключите к сети: ' : 'Update and connect these first: ') + own.outdated.join(', ')}
            </p>
          )}
          <div className="flex flex-wrap gap-2 items-center">
            {picker(target, setTarget, ru ? 'Выберите устройство' : 'Choose a device', 'main-target')}
            <button
              type="button"
              className="ms-btn-secondary text-xs min-h-9"
              data-testid="main-set-backup"
              disabled={!target}
              onClick={() => act(true, (p) => api.setBackupDevice(target, p), ru ? 'Запасное устройство назначено' : 'Backup device set')}
            >
              {ru ? 'Назначить запасным' : 'Make backup'}
            </button>
            <button
              type="button"
              className="ms-btn-secondary text-xs min-h-9"
              data-testid="main-transfer"
              disabled={!target}
              onClick={() =>
                setAsk({
                  title: ru ? 'Передать роль главного?' : 'Hand over the main role?',
                  text: ru
                    ? `Главным станет «${name(target)}»: оно будет принимать и отключать устройства. Это устройство останется в семье обычным.`
                    : `"${name(target)}" will approve and remove devices. This one stays in the family.`,
                  confirm: ru ? 'Передать' : 'Hand over',
                  run: () => act(true, (p) => api.transferOwnership(target, p), ru ? 'Роль передана' : 'Main role handed over'),
                })
              }
            >
              {ru ? 'Сделать главным' : 'Make main'}
            </button>
          </div>
          <button
            type="button"
            className="ms-btn-secondary text-xs min-h-9 max-w-full whitespace-normal text-left"
            data-testid="main-recovery-new"
            onClick={() => act(true, async (p) => setNewCode(await api.newRecoveryCode(p)), '')}
          >
            {own.has_recovery_code
              ? ru ? 'Заменить код восстановления (старый перестанет действовать)' : 'Replace the recovery code (the old one stops working)'
              : ru ? 'Создать код восстановления семьи' : 'Create a family recovery code'}
          </button>
          {newCode && (
            <div className="space-y-1">
              <code className="block text-sm font-mono break-all select-all" data-testid="main-recovery-code">
                {newCode}
              </code>
              <p className="text-[var(--status-warn)]">
                {ru
                  ? 'Запишите и храните отдельно от устройств: код показывается один раз. Кто его знает, может стать главным.'
                  : 'Write it down and keep it away from the devices: it is shown once. Whoever has it can become main.'}
              </p>
            </div>
          )}
        </>
      )}

      {!isMain && isBackup && !child && (
        <button type="button" className="ms-btn-secondary text-xs min-h-9" data-testid="main-takeover" onClick={takeoverAsk}>
          {ru ? 'Стать главным: прежнее потеряно или взломано' : 'Take over: the main device is lost'}
        </button>
      )}

      {!isMain && !isBackup && !child && (
        <div className="space-y-2" data-testid="main-voting">
          {own.votes_needed === null ? (
            <p className="text-[var(--text-secondary)]" data-testid="main-vote-none">
              {ru
                ? 'Голосовать некому: кроме главного нужно хотя бы два взрослых устройства. Если главное пропало, поможет код восстановления.'
                : 'No vote possible: at least two adult devices besides the main one are needed. Use the recovery code.'}
            </p>
          ) : (
            <>
              <p className="text-[var(--text-secondary)]">
                {ru
                  ? `Если главное пропало: взрослые голосуют за новое. Нужно голосов: ${own.votes_needed} из ${own.voters.length}.`
                  : `If the main device is lost, adults vote. Votes needed: ${own.votes_needed} of ${own.voters.length}.`}
              </p>
              {own.votes.map((v) => (
                <p key={v.by} data-testid="main-vote-row">
                  {who(v.by)} → {who(v.to)}
                </p>
              ))}
              <div className="flex flex-wrap gap-2 items-center">
                <select
                  className="ms-input text-xs"
                  data-testid="main-vote-target"
                  aria-label={ru ? 'За кого голосовать' : 'Vote for'}
                  value={candidate}
                  onChange={(e) => setCandidate(e.target.value)}
                >
                  <option value="">{ru ? 'За кого голосовать' : 'Vote for'}</option>
                  {own.voters.map((id) => (
                    <option key={id} value={id}>
                      {who(id)}
                    </option>
                  ))}
                </select>
                <button
                  type="button"
                  className="ms-btn-secondary text-xs min-h-9"
                  data-testid="main-vote"
                  disabled={!candidate}
                  onClick={() => act(true, (p) => api.voteMainDevice(candidate, p), ru ? 'Голос учтён' : 'Vote recorded')}
                >
                  {ru ? 'Проголосовать' : 'Vote'}
                </button>
                {myVote && (
                  <button
                    type="button"
                    className="ms-btn-secondary text-xs min-h-9"
                    onClick={() => act(true, (p) => api.voteMainDevice(null, p), ru ? 'Голос отозван' : 'Vote withdrawn')}
                  >
                    {ru ? 'Отозвать мой голос' : 'Withdraw my vote'}
                  </button>
                )}
              </div>
              {elected && (
                <button type="button" className="ms-btn-secondary text-xs min-h-9" data-testid="main-takeover" onClick={takeoverAsk}>
                  {ru ? 'Стать главным: голосов достаточно' : 'Take over: elected'}
                </button>
              )}
            </>
          )}
        </div>
      )}

      {!isMain && own.has_recovery_code && (
        <div className="flex flex-wrap gap-2 items-center">
          {child && (
            <p className="w-full text-[var(--text-secondary)]">
              {ru
                ? 'Детский режим на этом устройстве останется и после этого: он выключается паролем родителя.'
                : 'Child mode stays on: it is switched off with the parent password.'}
            </p>
          )}
          <input
            className="ms-input text-xs"
            data-testid="main-recovery-input"
            autoComplete="off"
            value={code}
            onChange={(e) => setCode(e.target.value)}
            placeholder={ru ? 'Код восстановления семьи' : 'Family recovery code'}
          />
          <button
            type="button"
            className="ms-btn-secondary text-xs min-h-9"
            data-testid="main-recovery-use"
            disabled={!code.trim()}
            onClick={() => act(false, () => api.takeoverFamily(code.trim()), ru ? 'Это устройство теперь главное' : 'This device is now main')}
          >
            {ru ? 'Стать главным по коду' : 'Become main with the code'}
          </button>
        </div>
      )}

      <div className="flex flex-wrap gap-2 items-center pt-2 border-t border-[var(--border-soft)]">
        {picker(lost, setLost, ru ? 'Устройство с проблемой' : 'Device with a problem', 'report-target')}
        <button
          type="button"
          className="ms-btn-secondary text-xs min-h-9"
          data-testid="report-send"
          disabled={!lost}
          onClick={() =>
            act(
              false,
              () => api.reportDevice(lost),
              ru ? 'Взрослые и главное устройство получат срочное уведомление' : 'Adults and the main device will be notified',
            )
          }
        >
          {ru ? 'Сообщить: потеряно или чужое, отключите' : 'Report lost or unknown'}
        </button>
      </div>

      {ask && (
        <ChatConfirmDialog
          title={ask.title}
          text={ask.text}
          testId="main-confirm"
          cancelLabel={ru ? 'Отмена' : 'Cancel'}
          onCancel={() => setAsk(null)}
          choices={[
            {
              id: 'main-yes',
              label: ask.confirm,
              danger: true,
              onSelect: () => {
                setAsk(null);
                ask.run();
              },
            },
          ]}
        />
      )}
    </div>
  );
};
