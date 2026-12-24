import {
  File,
  FileHeadphone,
  FileImage,
  FilePlay,
  FileSpreadsheet,
  FileText,
  type LucideIcon,
  Presentation,
} from "lucide-react";

/** Endings of files with their icon and, for the most common ones, the colour that teachers know. */
const KINDS: [endings: string, icon: LucideIcon, colour: string][] = [
  ["doc docx odt rtf", FileText, "text"],
  ["ppt pptx pps ppsx odp", Presentation, "slides"],
  ["xls xlsx ods csv", FileSpreadsheet, "table"],
  ["pdf", FileText, "pdf"],
  ["png jpg jpeg gif webp bmp tif tiff heic", FileImage, "picture"],
  ["mp3 m4a wav ogg", FileHeadphone, "other"],
  ["mp4 mov webm", FilePlay, "other"],
  ["txt md", FileText, "other"],
];

/** Shows of which kind a file is. */
export function FileIcon({ name }: { name: string }) {
  const ending = name.match(/\.(\w+)$/)?.[1].toLowerCase() ?? "";
  const kind = KINDS.find(([endings]) => endings.split(" ").includes(ending));
  const [, Icon, colour] = kind ?? ["", File, "other"];
  return <Icon className={`file-icon ${colour}`} />;
}
