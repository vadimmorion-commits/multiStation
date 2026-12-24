; MultiStation: установщик Windows (Inno Setup 6.5 и новее), волна 5, блок 28.
;
; Сборка: scripts\build_installer.ps1 (ISCC /DAppVersion=... /DSourceExe=... /DManifestDir=... /DOutputDir=...).
; Ставит программу для всех пользователей в %ProgramFiles%\MultiStation. Права на папку наследуются от Program Files
; (писать, менять права и удалять могут только Администраторы, SYSTEM и TrustedInstaller): это требование помощника
; «Мой ПК» (install_guard). В папке программы только dpp.exe, подписанный манифест и деинсталлятор Inno Setup; данных,
; журналов и библиотек (*.dll) там нет. Данные каждого пользователя: %LOCALAPPDATA%\MultiStation\data (их выбирает сама
; программа). %ProgramData%\MultiStation установщик не создаёт: это делает помощник «Мой ПК» со своими правами.
;
; Параметры командной строки (их передаёт программа при обновлении, см. src/install_mode.rs):
;   /CLOSEEVENT=<32 hex>  событие Local\MultiStation-Setup-<hex>: установщик сигналит им, что установка началась,
;                         и работающий узел закрывается сам (а при отмене в окне UAC продолжает работать);
;   /RELAUNCH=<hex>       после тихого обновления запустить программу с прежними аргументами (dpp.exe relaunch).
; Подписи издателя (Authenticode) нет и не будет: программа открытая и бесплатная, сертификат не покупаем (решение
; владельца); Windows показывает «Неизвестный издатель». Подлинность обновлений проверяет подписанный манифест релиза.
; Языки установщика и деинсталлятора: русский, английский, украинский (выбор по языку Windows, иначе английский).
; При удалении — два отдельных вопроса, по умолчанию «Нет», в тихом режиме не задаются: данные пользователя и резервные
; копии настроек «Мой ПК» (%ProgramData%\MultiStation\syshelp, страховка помощника).

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceExe
  #define SourceExe "..\target\release\dpp.exe"
#endif
#ifndef ManifestDir
  #define ManifestDir ""
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif

[Setup]
AppId={{6F2B8C3E-4D1A-4E7B-9C55-2A8E1F0D7B61}
AppName=MultiStation
AppVersion={#AppVersion}
AppVerName=MultiStation {#AppVersion}
AppPublisher=MultiStation
VersionInfoVersion={#AppVersion}
VersionInfoProductName=MultiStation
VersionInfoDescription=MultiStation Setup
DefaultDirName={autopf}\MultiStation
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir={#OutputDir}
OutputBaseFilename=MultiStation-Setup-{#AppVersion}
SetupIconFile=..\icons\multistation.ico
UninstallDisplayIcon={app}\dpp.exe
UninstallDisplayName=MultiStation
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; Обновление поверх работающей программы: сначала узел закрывается сам по событию (PrepareToInstall), что осталось
; (например, узлы других пользователей этого компьютера) закрывает Restart Manager.
CloseApplications=force
CloseApplicationsFilter=*.exe
RestartApplications=no
SetupMutex=MultiStationSetup,Global\MultiStationSetup
; Ярлык автозапуска и ответ про данные относятся к учётной записи, которая запускала установку (см. [Run], [Code]).
UsedUserAreasWarning=no
ShowLanguageDialog=no
LanguageDetectionMethod=uilanguage
TimeStampsInUTC=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "uk"; MessagesFile: "compiler:Languages\Ukrainian.isl"

[CustomMessages]
en.AutostartTask=Start MultiStation when I sign in to Windows
ru.AutostartTask=Запускать MultiStation при входе в Windows
en.MigratingStatus=Moving the previous installation...
ru.MigratingStatus=Перенос прежней установки...
en.RemoveDataQuestion=Also delete your MultiStation data?%n%n%1%n%nThese are the messages, files, device keys and settings of this Windows account. Deleting them cannot be undone. If you are not sure, choose No: the data stays, and everything will be in place after you install the program again.
ru.RemoveDataQuestion=Удалить также ваши данные MultiStation?%n%n%1%n%nЭто сообщения, файлы, ключи устройства и настройки этой учётной записи Windows. Удаление необратимо. Если не уверены, нажмите «Нет»: данные останутся, и после повторной установки всё будет на месте.
uk.AutostartTask=Запускати MultiStation під час входу в Windows
uk.MigratingStatus=Перенесення попереднього встановлення...
uk.RemoveDataQuestion=Видалити також ваші дані MultiStation?%n%n%1%n%nЦе повідомлення, файли, ключі пристрою та налаштування цього облікового запису Windows. Видалення незворотне. Якщо не впевнені, натисніть «Ні»: дані залишаться, і після повторного встановлення все буде на місці.
en.RemoveBackupsQuestion=Also delete the backups of "My PC" settings?%n%n%1%n%nThese are snapshots that the "My PC" helper saved before each change of Windows settings (for all users of this computer). Without them, the changes made through "My PC" can no longer be rolled back. If you are not sure, choose No: the backups stay.
ru.RemoveBackupsQuestion=Удалить также резервные копии настроек «Мой ПК»?%n%n%1%n%nЭто снимки, которые помощник «Мой ПК» сохранял перед каждым изменением настроек Windows (для всех пользователей этого компьютера). Без них откатить изменения, сделанные через «Мой ПК», будет невозможно. Если не уверены, нажмите «Нет»: копии останутся.
uk.RemoveBackupsQuestion=Видалити також резервні копії налаштувань «Мій ПК»?%n%n%1%n%nЦе знімки, які помічник «Мій ПК» зберігав перед кожною зміною налаштувань Windows (для всіх користувачів цього комп'ютера). Без них відкотити зміни, зроблені через «Мій ПК», буде неможливо. Якщо не впевнені, натисніть «Ні»: копії залишаться.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "autostart"; Description: "{cm:AutostartTask}"; Flags: unchecked

[InstallDelete]
; Манифест прежней версии не должен остаться рядом с новой программой (самопроверка сочла бы её изменённой).
Type: files; Name: "{app}\release-manifest.json"
Type: files; Name: "{app}\release-manifest.sig.json"

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "dpp.exe"; Flags: ignoreversion
#if ManifestDir != ""
; Подписанный манифест для dpp.exe (самопроверка «официальная сборка»). Он отдельный от манифеста релиза: тот содержит
; хеш самого установщика и поэтому не может лежать внутри него.
Source: "{#ManifestDir}\release-manifest.json"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#ManifestDir}\release-manifest.sig.json"; DestDir: "{app}"; Flags: ignoreversion
#endif

[Icons]
Name: "{autoprograms}\MultiStation"; Filename: "{app}\dpp.exe"; Parameters: "ui"; WorkingDir: "{app}"; Comment: "MultiStation"
Name: "{autodesktop}\MultiStation"; Filename: "{app}\dpp.exe"; Parameters: "ui"; WorkingDir: "{app}"; Comment: "MultiStation"; Tasks: desktopicon

[Registry]
; По этой записи программа понимает, что она установлена (src/install_mode.rs); пользователь без прав её не подделает.
Root: HKLM; Subkey: "Software\MultiStation"; ValueType: string; ValueName: "InstallDir"; ValueData: "{app}"; Flags: uninsdeletekey

[Run]
; Перенос установки 0.2.x из %LOCALAPPDATA%\MultiStation: от имени пользователя, который запустил установку (его профиль).
Filename: "{app}\dpp.exe"; Parameters: "migrate-legacy"; StatusMsg: "{cm:MigratingStatus}"; Flags: runasoriginaluser waituntilterminated
; Автозапуск: только при обычной установке с выбранной задачей (тихое обновление не возвращает выключенный в программе автозапуск).
Filename: "{sys}\reg.exe"; Parameters: "add ""HKCU\Software\Microsoft\Windows\CurrentVersion\Run"" /v MultiStation /t REG_SZ /d ""\""{app}\dpp.exe\"" ui --no-window"" /f"; Flags: runasoriginaluser runhidden waituntilterminated; Tasks: autostart; Check: not WizardSilent
; После тихого обновления: программа снова запускается с прежними аргументами.
Filename: "{app}\dpp.exe"; Parameters: "relaunch --args-hex {code:RelaunchHex}"; Flags: runasoriginaluser nowait; Check: HasRelaunch
Filename: "{app}\dpp.exe"; Parameters: "ui"; Description: "{cm:LaunchProgram,MultiStation}"; Flags: runasoriginaluser nowait postinstall skipifsilent; Check: not HasRelaunch

[UninstallRun]
; Правила брандмауэра, которые создал помощник «Мой ПК» (POST /api/network/firewall/helper: своя сеть и доступ снаружи),
; ограничены программой {app}\dpp.exe: вместе с программой удаляются все правила для неё (и разрешения, которые Windows
; создала по запросу брандмауэра). Правил нет — netsh завершается с ошибкой, удаление программы это не останавливает.
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=all program=""{app}\dpp.exe"""; Flags: runhidden waituntilterminated; RunOnceId: "RemoveFirewallRules"

[Code]
const
  EVENT_MODIFY_STATE = $0002;
  ATTR_DIRECTORY = $10;
  ATTR_REPARSE_POINT = $400;
  RUN_KEY = 'Software\Microsoft\Windows\CurrentVersion\Run';

function OpenEventW(dwDesiredAccess: Cardinal; bInheritHandle: Boolean; lpName: String): THandle;
  external 'OpenEventW@kernel32.dll stdcall';
function SetEvent(hEvent: THandle): Boolean;
  external 'SetEvent@kernel32.dll stdcall';
function CloseHandle(hObject: THandle): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';

function IsHexString(const S: String): Boolean;
var
  I: Integer;
  C: Char;
begin
  Result := Length(S) > 0;
  for I := 1 to Length(S) do
  begin
    C := S[I];
    if not (((C >= '0') and (C <= '9')) or ((C >= 'a') and (C <= 'f')) or ((C >= 'A') and (C <= 'F'))) then
    begin
      Result := False;
      Exit;
    end;
  end;
end;

{ Аргументы перезапуска: только шестнадцатеричные цифры (их разбирает и проверяет сама программа). }
function RelaunchHex(Param: String): String;
begin
  Result := ExpandConstant('{param:RELAUNCH|}');
  if (Length(Result) > 16384) or (not IsHexString(Result)) then
    Result := '';
end;

function HasRelaunch(): Boolean;
begin
  Result := RelaunchHex('') <> '';
end;

function CloseEventName(): String;
var
  H: String;
begin
  Result := '';
  H := ExpandConstant('{param:CLOSEEVENT|}');
  if (Length(H) = 32) and IsHexString(H) then
    Result := 'Local\MultiStation-Setup-' + Lowercase(H);
end;

{ Сколько процессов dpp.exe из папки программы работает (у всех пользователей этого компьютера). }
function AppProcesses(): Variant;
var
  Locator, Service: Variant;
  P: String;
begin
  P := ExpandConstant('{app}\dpp.exe');
  StringChangeEx(P, '\', '\\', True);
  StringChangeEx(P, '''', '\''', True);
  Locator := CreateOleObject('WbemScripting.SWbemLocator');
  Service := Locator.ConnectServer('.', 'root\CIMV2');
  Result := Service.ExecQuery('SELECT ProcessId FROM Win32_Process WHERE ExecutablePath = ''' + P + '''');
end;

function AppProcessCount(): Integer;
begin
  try
    Result := AppProcesses().Count;
  except
    Result := 0;
  end;
end;

procedure WaitForAppExit(Seconds: Integer);
var
  I: Integer;
begin
  for I := 1 to Seconds * 2 do
  begin
    if AppProcessCount() = 0 then
      Exit;
    Sleep(500);
  end;
end;

{ Установка начинается: программа, которая запустила установщик, закрывается сама (окна, помощник, базы). }
procedure SignalNodeToClose();
var
  Name: String;
  H: THandle;
begin
  Name := CloseEventName();
  if Name = '' then
    Exit;
  H := OpenEventW(EVENT_MODIFY_STATE, False, Name);
  if H <> 0 then
  begin
    SetEvent(H);
    CloseHandle(H);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  SignalNodeToClose();
  { Узел выходит сам (до 20 с с остановкой помощника); оставшиеся закроет Restart Manager. }
  WaitForAppExit(45);
end;

procedure StopAppForUninstall();
var
  Items, Item: Variant;
  I: Integer;
begin
  try
    Items := AppProcesses();
    for I := 0 to Items.Count - 1 do
    begin
      Item := Items.ItemIndex(I);
      Item.Terminate(0);
    end;
  except
  end;
  WaitForAppExit(10);
end;

function IsReparsePoint(const Path: String): Boolean;
var
  F: TFindRec;
begin
  Result := True;
  if FindFirst(Path, F) then
  begin
    try
      Result := (F.Attributes and ATTR_REPARSE_POINT) <> 0;
    finally
      FindClose(F);
    end;
  end;
end;

{ Удаление папки данных без перехода по ссылкам и точкам соединения: ссылка удаляется сама, её цель не трогается. }
procedure SafeDelTree(const Dir: String);
var
  F: TFindRec;
  P: String;
begin
  if FindFirst(Dir + '\*', F) then
  begin
    try
      repeat
        if (F.Name <> '.') and (F.Name <> '..') then
        begin
          P := Dir + '\' + F.Name;
          if (F.Attributes and ATTR_REPARSE_POINT) <> 0 then
          begin
            if (F.Attributes and ATTR_DIRECTORY) <> 0 then
              RemoveDir(P)
            else
              DeleteFile(P);
          end
          else if (F.Attributes and ATTR_DIRECTORY) <> 0 then
          begin
            SafeDelTree(P);
            RemoveDir(P);
          end
          else
            DeleteFile(P);
        end;
      until not FindNext(F);
    finally
      FindClose(F);
    end;
  end;
end;

{ ---------- Резервные копии настроек «Мой ПК» (страховка помощника) ----------
  Помощник с правами хранит их в %ProgramData%\MultiStation\syshelp\<SID>\<сеанс>\ (src/syshelp/helper/win.rs, WinStore):
  сеанс h<секунды>-<8 hex>, файлы <4 цифры>-<операция>.json, <4 цифры>-export.reg, journal.jsonl. Удаляется только
  это и только по точным именам; ссылки и точки соединения не открываются; чужое (в том числе отложенное помощником
  <имя>.untrusted-…) остаётся, а папки удаляются, только если опустели. }

function IsDigitsOnly(const S: String): Boolean;
var
  I: Integer;
begin
  Result := Length(S) > 0;
  for I := 1 to Length(S) do
    if (S[I] < '0') or (S[I] > '9') then
    begin
      Result := False;
      Exit;
    end;
end;

function IsLowerHex(const S: String; Len: Integer): Boolean;
var
  I: Integer;
begin
  Result := Length(S) = Len;
  if Result then
    for I := 1 to Length(S) do
      if not (((S[I] >= '0') and (S[I] <= '9')) or ((S[I] >= 'a') and (S[I] <= 'f'))) then
      begin
        Result := False;
        Exit;
      end;
end;

{ Текстовый SID: S-1-<части из 1..10 цифр через дефис>, не длиннее 184 знаков. }
function IsSidName(const S: String): Boolean;
var
  Rest, Part: String;
  P: Integer;
begin
  Result := False;
  if (Length(S) > 184) or (Copy(S, 1, 4) <> 'S-1-') then
    Exit;
  Rest := Copy(S, 5, Length(S));
  repeat
    P := Pos('-', Rest);
    if P > 0 then
    begin
      Part := Copy(Rest, 1, P - 1);
      Rest := Copy(Rest, P + 1, Length(Rest));
    end
    else
    begin
      Part := Rest;
      Rest := '';
    end;
    if (not IsDigitsOnly(Part)) or (Length(Part) > 10) then
      Exit;
  until P = 0;
  Result := True;
end;

{ Сеанс помощника: h<1..12 цифр>-<8 hex>. }
function IsSessionName(const S: String): Boolean;
var
  P: Integer;
begin
  Result := False;
  if Copy(S, 1, 1) <> 'h' then
    Exit;
  P := Pos('-', S);
  if (P < 3) or (P > 14) then
    Exit;
  Result := IsDigitsOnly(Copy(S, 2, P - 2)) and IsLowerHex(Copy(S, P + 1, Length(S)), 8);
end;

function IsStoreFileName(const S: String): Boolean;
var
  Op: String;
begin
  Result := S = 'journal.jsonl';
  if Result or (Length(S) < 6) or (not IsDigitsOnly(Copy(S, 1, 4))) or (S[5] <> '-') then
    Exit;
  Op := Copy(S, 6, Length(S));
  Result := (Op = 'export.reg') or (Op = 'registry_set_dword.json') or (Op = 'registry_set_string.json') or
    (Op = 'registry_delete_value.json') or (Op = 'service_set_start.json') or (Op = 'service_start.json') or
    (Op = 'service_stop.json') or (Op = 'hibernation_set.json') or (Op = 'restore_snapshot.json');
end;

function IsPlainDir(const F: TFindRec): Boolean;
begin
  Result := ((F.Attributes and ATTR_DIRECTORY) <> 0) and ((F.Attributes and ATTR_REPARSE_POINT) = 0);
end;

function HelperBackupsDir(): String;
begin
  Result := ExpandConstant('{commonappdata}\MultiStation\syshelp');
end;

function HasHelperBackups(): Boolean;
begin
  Result := DirExists(HelperBackupsDir()) and (not IsReparsePoint(ExpandConstant('{commonappdata}\MultiStation')))
    and (not IsReparsePoint(HelperBackupsDir()));
end;

procedure DeleteSessionFiles(const SesDir: String);
var
  F: TFindRec;
begin
  if FindFirst(SesDir + '\*', F) then
  begin
    try
      repeat
        if ((F.Attributes and (ATTR_DIRECTORY or ATTR_REPARSE_POINT)) = 0) and IsStoreFileName(F.Name) then
          DeleteFile(SesDir + '\' + F.Name);
      until not FindNext(F);
    finally
      FindClose(F);
    end;
  end;
end;

procedure DeleteHelperBackups();
var
  Root, SidDir, SesDir: String;
  FS, FE: TFindRec;
begin
  if not HasHelperBackups() then
    Exit;
  Root := HelperBackupsDir();
  if FindFirst(Root + '\*', FS) then
  begin
    try
      repeat
        if IsPlainDir(FS) and IsSidName(FS.Name) then
        begin
          SidDir := Root + '\' + FS.Name;
          if FindFirst(SidDir + '\*', FE) then
          begin
            try
              repeat
                if IsPlainDir(FE) and IsSessionName(FE.Name) then
                begin
                  SesDir := SidDir + '\' + FE.Name;
                  DeleteSessionFiles(SesDir);
                  RemoveDir(SesDir);
                end;
              until not FindNext(FE);
            finally
              FindClose(FE);
            end;
          end;
          RemoveDir(SidDir);
        end;
      until not FindNext(FS);
    finally
      FindClose(FS);
    end;
  end;
  RemoveDir(Root);
  RemoveDir(ExpandConstant('{commonappdata}\MultiStation'));
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DataDir, RunCmd: String;
begin
  if CurUninstallStep = usUninstall then
  begin
    StopAppForUninstall();
    { Автозапуск этой учётной записи, если он ведёт на удаляемую программу. }
    if RegQueryStringValue(HKCU, RUN_KEY, 'MultiStation', RunCmd) then
      if Pos(Lowercase(ExpandConstant('{app}\dpp.exe')), Lowercase(RunCmd)) > 0 then
        RegDeleteValue(HKCU, RUN_KEY, 'MultiStation');
  end;
  { Данные по умолчанию остаются; удалить их можно только явным «Да» (кнопка по умолчанию — «Нет»). }
  if (CurUninstallStep = usPostUninstall) and (not UninstallSilent) then
  begin
    DataDir := ExpandConstant('{localappdata}\MultiStation\data');
    if DirExists(DataDir) and (not IsReparsePoint(DataDir)) then
      if MsgBox(FmtMessage(CustomMessage('RemoveDataQuestion'), [DataDir]), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
      begin
        SafeDelTree(DataDir);
        RemoveDir(DataDir);
        RemoveDir(ExpandConstant('{localappdata}\MultiStation'));
      end;
    { Резервные копии настроек «Мой ПК» — отдельный вопрос, тоже только по явному «Да»; в тихом режиме остаются. }
    if HasHelperBackups() then
      if MsgBox(FmtMessage(CustomMessage('RemoveBackupsQuestion'), [HelperBackupsDir()]), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
        DeleteHelperBackups();
  end;
end;
