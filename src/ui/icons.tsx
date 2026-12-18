import {
  AlignLeft,
  ArrowRight,
  Captions,
  BatteryCharging,
  Check,
  ChevronDown,
  ChevronUp,
  Cpu,
  Download,
  Droplet,
  FileText,
  Folder,
  FolderOpen,
  FolderTree,
  Gauge,
  HardDrive,
  Headphones,
  LayoutGrid,
  ListTodo,
  Link2,
  MemoryStick,
  Minus,
  Music2,
  PanelsTopLeft,
  Pause,
  Pencil,
  Play,
  Plus,
  Repeat,
  RotateCw,
  Settings2,
  SkipBack,
  SkipForward,
  Timer,
  Type,
  Undo2,
  Volume1,
  Volume2,
  VolumeX,
  Wifi,
  WifiOff,
  X,
  type LucideIcon,
  type LucideProps,
} from "lucide-react";

/**
 * One icon set: lucide. Miro only chooses size and stroke; it never mixes in
 * hand-drawn glyphs, emoji, or Unicode stand-ins.
 */
function miroIcon(Icon: LucideIcon) {
  return function MiroIcon({ size = 14, strokeWidth = 1.8, ...props }: LucideProps) {
    return <Icon size={size} strokeWidth={strokeWidth} {...props} />;
  };
}

export const MusicIcon = miroIcon(Music2);
export const WidgetsIcon = miroIcon(LayoutGrid);
export const LyricsIcon = miroIcon(AlignLeft);
export const CaptionsIcon = miroIcon(Captions);
export const UsageIcon = miroIcon(Gauge);
export const FocusIcon = miroIcon(Timer);
export const WaterIcon = miroIcon(Droplet);
export const ShelfIcon = miroIcon(FolderOpen);
export const LayoutsIcon = miroIcon(PanelsTopLeft);
export const TodoIcon = miroIcon(ListTodo);
export const SorterIcon = miroIcon(FolderTree);
export const ArrowRightIcon = miroIcon(ArrowRight);
export const SystemIcon = miroIcon(Cpu);
export const SettingsIcon = miroIcon(Settings2);

export const PlayIcon = miroIcon(Play);
export const PauseIcon = miroIcon(Pause);
export const PreviousIcon = miroIcon(SkipBack);
export const NextIcon = miroIcon(SkipForward);
export const CheckIcon = miroIcon(Check);
export const FileIcon = miroIcon(FileText);
export const FolderIcon = miroIcon(Folder);
export const LinkIcon = miroIcon(Link2);
export const TextIcon = miroIcon(Type);

/* Volume: the icon reads the level itself — muted, low, high. */
export const VolumeMutedIcon = miroIcon(VolumeX);
export const VolumeLowIcon = miroIcon(Volume1);
export const VolumeHighIcon = miroIcon(Volume2);
export const PlusIcon = miroIcon(Plus);
export const MinusIcon = miroIcon(Minus);
export const RepeatIcon = miroIcon(Repeat);
export const CloseIcon = miroIcon(X);
export const UndoIcon = miroIcon(Undo2);
export const UpdateDownloadIcon = miroIcon(Download);
export const UpdateRetryIcon = miroIcon(RotateCw);
export const PencilIcon = miroIcon(Pencil);

/* Transient state icons — charger, headphones, Wi-Fi. Same set, same stroke. */
export const ChargingIcon = miroIcon(BatteryCharging);
export const HeadphonesIcon = miroIcon(Headphones);
export const WifiIcon = miroIcon(Wifi);
export const WifiOffIcon = miroIcon(WifiOff);
export const ChevronUpIcon = miroIcon(ChevronUp);
export const ChevronDownIcon = miroIcon(ChevronDown);

/* System stats row icons. */
export const MemoryIcon = miroIcon(MemoryStick);
export const DiskIcon = miroIcon(HardDrive);
