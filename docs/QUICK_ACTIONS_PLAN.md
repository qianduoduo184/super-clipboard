# 快捷操作功能设计方案

## 概述

为不同类型的剪贴板内容提供智能快捷操作，提升用户效率。例如链接可直接打开、代码可高亮预览、邮件地址可快速编写邮件等。

## 目标用户价值

- **减少操作步骤**：从"复制 → 切换应用 → 粘贴 → 执行"变为"点击快捷操作"
- **提升效率**：常见场景一键完成（打开链接、拨打电话、发送邮件）
- **增强预览**：代码高亮、JSON 格式化、颜色预览等
- **智能识别**：自动检测内容类型，动态显示相关操作

## 一、内容类型识别

### 1.1 识别规则

在 `src/lib/clipboard-model.js` 中新增内容检测函数：

```javascript
/**
 * 检测剪贴板内容的子类型
 * @param {string} text - 文本内容
 * @param {string} type - 基础类型 (text/html/image/files)
 * @returns {string[]} 检测到的子类型数组
 */
export function detectContentSubTypes(text, type) {
  if (type !== 'text' || !text) return [];
  
  const subTypes = [];
  const trimmed = text.trim();
  
  // URL 检测（支持多种协议）
  if (/^https?:\/\/[^\s]+$/i.test(trimmed)) {
    subTypes.push('url');
  }
  
  // 邮箱检测
  if (/^[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}$/.test(trimmed)) {
    subTypes.push('email');
  }
  
  // 电话号码检测（中国手机号、固话）
  if (/^(\+86)?1[3-9]\d{9}$/.test(trimmed.replace(/[\s-]/g, ''))) {
    subTypes.push('phone');
  }
  
  // 颜色代码检测（Hex、RGB、HSL）
  if (/^#([0-9A-Fa-f]{3}|[0-9A-Fa-f]{6})$/.test(trimmed) ||
      /^rgb\(\s*\d+\s*,\s*\d+\s*,\s*\d+\s*\)$/i.test(trimmed) ||
      /^hsl\(\s*\d+\s*,\s*\d+%\s*,\s*\d+%\s*\)$/i.test(trimmed)) {
    subTypes.push('color');
  }
  
  // JSON 检测
  if ((trimmed.startsWith('{') && trimmed.endsWith('}')) ||
      (trimmed.startsWith('[') && trimmed.endsWith(']'))) {
    try {
      JSON.parse(trimmed);
      subTypes.push('json');
    } catch {}
  }
  
  // 代码检测（启发式：包含常见编程关键字和符号）
  const codeIndicators = [
    /function\s+\w+\s*\(/,
    /const\s+\w+\s*=/,
    /import\s+.*\s+from/,
    /class\s+\w+\s*{/,
    /<\w+[^>]*>/,  // HTML tag
    /def\s+\w+\s*\(/,  // Python
    /public\s+class/,  // Java
  ];
  if (codeIndicators.some(regex => regex.test(text))) {
    subTypes.push('code');
  }
  
  // 文件路径检测（Windows/Unix）
  if (/^([a-zA-Z]:\\|\/|\.\/|\.\.\/)[^\n]+$/i.test(trimmed)) {
    subTypes.push('filepath');
  }
  
  // IP 地址检测
  if (/^\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}(:\d+)?$/.test(trimmed)) {
    subTypes.push('ip');
  }
  
  return subTypes;
}
```

### 1.2 数据模型扩展

在 `ClipboardItem` 类型中添加 `subTypes` 字段：

```typescript
type ClipboardItem = {
  id: string;
  type: ClipboardType;
  subTypes?: string[];  // 新增：子类型标记
  preview: string;
  contentPath: string | null;
  favorite: boolean;
  pinned: boolean;
  updatedAt: number;
  size: string;
  source: string;
};
```

在 `mapBackendItemToViewItem` 中调用检测函数：

```javascript
export function mapBackendItemToViewItem(item) {
  const subTypes = detectContentSubTypes(item.preview, item.type);
  return {
    // ... 现有字段
    subTypes,
  };
}
```

## 二、快捷操作定义

### 2.1 操作配置

在 `src/lib/quick-actions.js` 中定义操作：

```javascript
/**
 * 快捷操作配置
 * @typedef {Object} QuickAction
 * @property {string} id - 操作唯一标识
 * @property {string} label - 显示文本
 * @property {string} icon - 图标名称（lucide-react）
 * @property {string[]} subTypes - 适用的子类型
 * @property {Function} handler - 执行函数
 * @property {number} priority - 优先级（越小越靠前）
 */

export const QUICK_ACTIONS = [
  // URL 相关
  {
    id: 'open-url',
    label: '打开链接',
    icon: 'ExternalLink',
    subTypes: ['url'],
    priority: 1,
    handler: async (text) => {
      const { open } = await import('@tauri-apps/plugin-opener');
      await open(text.trim());
    },
  },
  {
    id: 'copy-url',
    label: '仅复制链接',
    icon: 'Copy',
    subTypes: ['url'],
    priority: 2,
    handler: async (text) => {
      await navigator.clipboard.writeText(text.trim());
    },
  },
  
  // 邮箱相关
  {
    id: 'send-email',
    label: '发送邮件',
    icon: 'Mail',
    subTypes: ['email'],
    priority: 1,
    handler: async (text) => {
      const { open } = await import('@tauri-apps/plugin-opener');
      await open(`mailto:${text.trim()}`);
    },
  },
  
  // 电话相关
  {
    id: 'call-phone',
    label: '拨打电话',
    icon: 'Phone',
    subTypes: ['phone'],
    priority: 1,
    handler: async (text) => {
      // Windows 上打开 Skype/Teams 等
      const { open } = await import('@tauri-apps/plugin-opener');
      const phone = text.replace(/[\s-]/g, '');
      await open(`tel:${phone}`);
    },
  },
  
  // JSON 相关
  {
    id: 'format-json',
    label: '格式化 JSON',
    icon: 'Code2',
    subTypes: ['json'],
    priority: 1,
    handler: async (text, item, setItems) => {
      try {
        const formatted = JSON.stringify(JSON.parse(text), null, 2);
        // 更新预览内容为格式化后的 JSON
        setItems(items => items.map(i => 
          i.id === item.id 
            ? { ...i, preview: formatted, _jsonFormatted: true }
            : i
        ));
      } catch (error) {
        console.error('JSON format failed:', error);
      }
    },
  },
  {
    id: 'copy-json-minified',
    label: '压缩复制',
    icon: 'Minimize2',
    subTypes: ['json'],
    priority: 2,
    handler: async (text) => {
      const minified = JSON.stringify(JSON.parse(text));
      await navigator.clipboard.writeText(minified);
    },
  },
  
  // 代码相关
  {
    id: 'search-code',
    label: '搜索代码',
    icon: 'Search',
    subTypes: ['code'],
    priority: 2,
    handler: async (text) => {
      const { open } = await import('@tauri-apps/plugin-opener');
      const encoded = encodeURIComponent(text.trim().slice(0, 200));
      await open(`https://www.google.com/search?q=${encoded}`);
    },
  },
  
  // 文件路径相关
  {
    id: 'open-in-explorer',
    label: '打开位置',
    icon: 'FolderOpen',
    subTypes: ['filepath'],
    priority: 1,
    handler: async (text) => {
      const { Command } = await import('@tauri-apps/plugin-shell');
      const path = text.trim();
      // Windows: explorer /select,"path"
      await Command.create('explorer', ['/select,', path]).execute();
    },
  },
  
  // IP 地址相关
  {
    id: 'ping-ip',
    label: 'Ping 测试',
    icon: 'Activity',
    subTypes: ['ip'],
    priority: 1,
    handler: async (text) => {
      const { Command } = await import('@tauri-apps/plugin-shell');
      const ip = text.trim();
      // 打开终端执行 ping
      await Command.create('cmd', ['/c', 'start', 'cmd', '/k', `ping ${ip}`]).execute();
    },
  },
  
  // 颜色相关
  {
    id: 'preview-color',
    label: '预览颜色',
    icon: 'Palette',
    subTypes: ['color'],
    priority: 1,
    handler: null,  // 不需要执行，只在预览区显示色块
  },
];

/**
 * 获取适用于某项内容的快捷操作
 */
export function getQuickActionsForItem(item) {
  if (!item.subTypes || item.subTypes.length === 0) {
    return [];
  }
  
  return QUICK_ACTIONS
    .filter(action => action.subTypes.some(type => item.subTypes.includes(type)))
    .sort((a, b) => a.priority - b.priority);
}
```

## 三、UI 实现

### 3.1 详情面板快捷操作按钮

在 `src/App.tsx` 的详情面板中添加快捷操作区域：

```tsx
import { getQuickActionsForItem } from './lib/quick-actions';
import { ExternalLink, Mail, Phone, Code2, /* ... */ } from 'lucide-react';

// 图标映射
const ICON_MAP = {
  ExternalLink, Mail, Phone, Code2, // ... 其他图标
};

// 在详情面板中渲染
<aside className="detail-pane">
  {selectedItem ? (
    <>
      <div className="detail-header">
        <span className="detail-type">{getTypeLabel(selectedItem.type)}</span>
        <span>{selectedItem.size}</span>
      </div>
      
      {/* 快捷操作区域 */}
      {(() => {
        const quickActions = getQuickActionsForItem(selectedItem);
        if (quickActions.length > 0) {
          return (
            <div className="quick-actions">
              {quickActions.map(action => {
                const Icon = ICON_MAP[action.icon];
                return (
                  <button
                    key={action.id}
                    className="quick-action-btn"
                    onClick={() => action.handler?.(selectedItem.preview, selectedItem, setItems)}
                  >
                    {Icon && <Icon size={16} />}
                    {action.label}
                  </button>
                );
              })}
            </div>
          );
        }
        return null;
      })()}
      
      {/* 颜色预览（如果是颜色类型） */}
      {selectedItem.subTypes?.includes('color') && (
        <div className="color-preview">
          <div 
            className="color-swatch" 
            style={{ backgroundColor: selectedItem.preview }}
          />
          <span className="color-label">{selectedItem.preview}</span>
        </div>
      )}
      
      {/* 现有的预览区域 */}
      {selectedItem.type === 'image' && selectedItem.contentPath ? (
        <div className="image-preview">
          <img src={convertFileSrc(selectedItem.contentPath)} alt="剪贴板图片预览" />
        </div>
      ) : (
        <pre className={selectedItem.subTypes?.includes('code') ? 'code-preview' : ''}>
          {selectedItem.preview}
        </pre>
      )}
      
      {/* 现有的操作按钮 */}
      <div className="detail-actions">
        {/* ... 现有按钮 */}
      </div>
    </>
  ) : (
    <div className="empty-state">选择一条记录查看详情</div>
  )}
</aside>
```

### 3.2 历史列表内联快捷操作

在历史列表项中显示小图标提示：

```tsx
<button className="history-item">
  {/* ... 现有内容 */}
  <span className="item-main">
    <span className="item-preview">
      {/* 内联快捷操作图标 */}
      {item.subTypes?.includes('url') && (
        <ExternalLink size={12} className="inline-action-hint" />
      )}
      {getVisualPreview(item)}
    </span>
    <span className="item-meta">{formatTime(item.updatedAt)}</span>
  </span>
  {/* ... */}
</button>
```

### 3.3 CSS 样式

在 `src/styles.css` 中添加：

```css
/* 快捷操作区域 */
.quick-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin: 12px 0;
  padding: 12px;
  border: 1px solid var(--border-soft);
  border-radius: 7px;
  background: var(--panel-soft);
}

.quick-action-btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-height: 32px;
  padding: 0 12px;
  border: 1px solid var(--border);
  border-radius: 6px;
  color: var(--primary);
  background: var(--panel);
  font-size: 13px;
  transition: all 0.15s;
}

.quick-action-btn:hover {
  background: var(--primary-soft);
  border-color: var(--primary);
}

/* 颜色预览 */
.color-preview {
  display: flex;
  align-items: center;
  gap: 12px;
  margin: 12px 0;
  padding: 12px;
  border: 1px solid var(--border-soft);
  border-radius: 7px;
  background: var(--panel-soft);
}

.color-swatch {
  width: 48px;
  height: 48px;
  border: 2px solid var(--border);
  border-radius: 6px;
  box-shadow: 0 2px 4px rgba(0, 0, 0, 0.1);
}

.color-label {
  font-family: 'Cascadia Code', Consolas, monospace;
  font-size: 13px;
  color: var(--text-strong);
}

/* 代码高亮预览 */
.code-preview {
  font-family: 'Cascadia Code', Consolas, monospace;
  font-size: 12px;
  line-height: 1.5;
  background: var(--panel-soft);
  border: 1px solid var(--border-soft);
}

/* 内联操作提示图标 */
.inline-action-hint {
  display: inline-block;
  margin-right: 4px;
  color: var(--primary);
  opacity: 0.6;
  vertical-align: middle;
}
```

## 四、实现阶段

### 阶段 1：基础识别（1-2 天）
- [ ] 实现 `detectContentSubTypes` 函数
- [ ] 在 `mapBackendItemToViewItem` 中集成
- [ ] 添加单元测试（URL、邮箱、电话、颜色、JSON 识别）

### 阶段 2：核心操作（2-3 天）
- [ ] 实现 URL 打开功能
- [ ] 实现邮箱发送功能
- [ ] 实现 JSON 格式化功能
- [ ] 实现颜色预览功能
- [ ] 添加快捷操作按钮 UI

### 阶段 3：高级操作（3-4 天）
- [ ] 代码语法高亮（集成 highlight.js 或 Prism.js）
- [ ] 文件路径快速打开
- [ ] IP 地址 Ping 测试
- [ ] 电话号码拨打
- [ ] 搜索引擎快捷搜索

### 阶段 4：用户配置（2-3 天）
- [ ] 快捷操作开关（设置页面）
- [ ] 自定义操作顺序
- [ ] 自定义默认浏览器/邮件客户端
- [ ] 操作历史统计

## 五、技术细节

### 5.1 依赖库

```json
{
  "dependencies": {
    "@tauri-apps/plugin-opener": "2.0.0",  // 打开 URL/文件
    "@tauri-apps/plugin-shell": "2.0.0",   // 执行系统命令
    "highlight.js": "^11.9.0"              // 可选：代码高亮
  }
}
```

### 5.2 权限配置

在 `src-tauri/capabilities/default.json` 中添加：

```json
{
  "permissions": [
    "opener:default",
    "shell:allow-execute",
    "shell:allow-open"
  ]
}
```

### 5.3 安全考虑

- **URL 打开前验证**：检查协议（仅允许 http/https/mailto/tel）
- **命令执行限制**：仅允许白名单命令（explorer、cmd /c ping）
- **路径遍历防护**：验证文件路径在合法范围内
- **用户确认**：危险操作（执行命令、打开本地文件）需用户确认

### 5.4 性能优化

- **懒加载识别**：仅在预览或详情面板打开时才执行识别
- **缓存识别结果**：避免重复检测同一内容
- **异步操作**：网络请求、文件打开等操作使用异步防止阻塞 UI

## 六、用户体验优化

### 6.1 智能提示
- 历史列表项显示小图标提示内容类型
- Hover 时显示可用快捷操作数量

### 6.2 快捷键支持
- `Ctrl+O`：打开链接/文件
- `Ctrl+E`：发送邮件
- `Ctrl+F`：格式化 JSON

### 6.3 操作反馈
- 操作成功/失败的 Toast 提示
- 正在执行时的 Loading 状态

## 七、测试计划

### 7.1 单元测试

```javascript
// src/lib/quick-actions.test.js
test('detectContentSubTypes identifies URLs', () => {
  assert.deepEqual(
    detectContentSubTypes('https://example.com', 'text'),
    ['url']
  );
});

test('detectContentSubTypes identifies emails', () => {
  assert.deepEqual(
    detectContentSubTypes('user@example.com', 'text'),
    ['email']
  );
});

test('detectContentSubTypes identifies JSON', () => {
  assert.deepEqual(
    detectContentSubTypes('{"key":"value"}', 'text'),
    ['json']
  );
});
```

### 7.2 集成测试
- [ ] 打开各种类型的 URL
- [ ] 发送邮件到各种邮箱
- [ ] 格式化复杂 JSON
- [ ] 预览各种颜色格式

### 7.3 边缘情况
- [ ] 无效 URL 处理
- [ ] 错误 JSON 处理
- [ ] 超长内容处理
- [ ] 特殊字符处理

## 八、未来扩展

- **AI 识别**：使用 AI 识别更复杂的内容类型（合同、发票、名片等）
- **自定义操作**：用户可添加自定义快捷操作（URL 模板、自定义命令）
- **操作链**：组合多个操作（如"格式化 JSON → 复制 → 打开浏览器"）
- **上下文感知**：根据来源应用推荐不同操作
- **操作历史**：记录用户最常用的操作，智能排序

## 总结

**优先级：中**  
**预估工作量：8-12 天**  
**技术风险：低**  
**用户价值：高**

建议先实现阶段 1 和阶段 2（基础识别 + 核心操作），验证用户反馈后再决定是否继续阶段 3 和阶段 4。
