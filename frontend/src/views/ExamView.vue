<template>
  <div class="exam-page">
    <!-- 顶部栏 -->
    <header class="header">
      <div class="header-content">
        <div class="header-logos">
          <img v-if="settings.instituteLogo" :src="settings.instituteLogo" class="logo" alt="学校Logo">
          <img v-if="settings.collegeLogo" :src="settings.collegeLogo" class="logo" alt="学院Logo">
        </div>
        <h1 class="header-title">{{ settings.title }}</h1>
        <div class="header-controls">
          <span v-if="examStore.currentStudent" class="current-student">
            当前考生: {{ examStore.currentStudent }}
          </span>
          <a href="/editor" target="_blank" class="nav-btn" data-guide="nav-editor">题库管理</a>
          <a href="/export" target="_blank" class="nav-btn" data-guide="nav-export">导出</a>
          <a href="/settings" target="_blank" class="nav-btn" data-guide="nav-settings">设置</a>
          <a href="/help" target="_blank" class="nav-btn">帮助</a>
        </div>
      </div>
    </header>

    <!-- 主内容区 -->
    <main class="main-content">
      <!-- 左侧面板 - 考试流程 -->
      <aside class="left-panel" :class="{ collapsed: leftPanelCollapsed }">
        <button class="panel-toggle" @click="leftPanelCollapsed = !leftPanelCollapsed">
          {{ leftPanelCollapsed ? '▶' : '◀' }}
        </button>
        <div v-if="!leftPanelCollapsed" class="panel-content">
          <h3>面试流程</h3>
          <div class="step-list">
            <div
              v-for="step in steps"
              :key="step.id"
              :class="['step-item', { active: examStore.currentStep === step.id, completed: examStore.currentStep > step.id }]"
              @click="goToStep(step.id)"
            >
              <span class="step-number">{{ step.id }}</span>
              <span class="step-name">{{ step.name }}</span>
            </div>
          </div>
        </div>
      </aside>

      <!-- 中间内容区 -->
      <section class="center-panel">
        <!-- 考生输入区 / 开始考试 -->
        <div v-if="!examStore.currentStudent" class="student-input-area">
          <h2>{{ settings.title || '研究生复试面试' }}</h2>
          <p class="subtitle">点击下方按钮开始考试，系统将自动分配考生编号</p>
          <p v-if="questionBankEmpty" class="first-use-hint">
            题库还是空的？
            <button type="button" class="guide-link" @click="openBeginnerGuide">查看新手指引</button>
          </p>
          <button @click="startExam" :disabled="isProcessing" class="load-btn" data-guide="start-exam">开始考试</button>
        </div>

        <!-- 考试内容区 -->
        <div v-else class="exam-content">
          <div class="step-header">
            <h2>{{ examStore.stepName }}</h2>
            <Timer ref="timerRef" />
          </div>

          <!-- 步骤内容 -->
          <div class="step-content">
            <StepContent ref="stepContentRef" :step="examStore.currentStep" />
          </div>

          <!-- 控制按钮 -->
          <div class="step-controls">
            <button
              @click="prevStep"
              :disabled="examStore.currentStep <= 1"
              class="control-btn prev"
            >
              ◀ 上一步
            </button>
            <button @click="completeExam" class="control-btn complete">
              ✓ 完成考试
            </button>
            <button
              @click="nextStep"
              :disabled="examStore.currentStep >= examStore.totalSteps || isProcessing"
              class="control-btn next"
            >
              {{ isProcessing ? '处理中...' : '下一步 ▶' }}
            </button>
          </div>

          <!-- 下一个考生按钮（考试完成后显示） -->
          <div v-if="examStore.examStatus === 'completed'" class="next-student-section">
            <p class="next-tip">考生 {{ examStore.currentStudent }} 考试已完成</p>
            <button @click="nextStudent" class="next-student-btn">
              下一个考生 →
            </button>
          </div>
        </div>
      </section>

      <!-- 右侧面板 - 控制面板 -->
      <aside class="right-panel" :class="{ collapsed: rightPanelCollapsed }">
        <button class="panel-toggle" @click="rightPanelCollapsed = !rightPanelCollapsed">
          {{ rightPanelCollapsed ? '◀' : '▶' }}
        </button>
        <div v-if="!rightPanelCollapsed" class="panel-content">
          <h3>控制面板</h3>
          <div class="control-section">
            <h4>考试状态</h4>
            <p :class="['status-badge', examStore.examStatus]">
              {{ statusText }}
            </p>
          </div>
          <div class="control-section">
            <h4>快速操作</h4>
            <button @click="resetExam" class="quick-btn danger">重置考试</button>
          </div>
        </div>
      </aside>
    </main>

    <!-- 底部版权 -->
    <footer class="footer">
      <p>{{ settings.footerCopyright || '版权所有 © 2026 北京石油化工学院 | 研究生复试管理系统 V1.0 | 软著登记号：2026SR1230722' }}</p>
    </footer>

    <!-- 首次使用新手指引（题库为空时自动开启 4 步高亮演示） -->
    <Transition name="guide-fade">
      <div
        v-if="showBeginnerGuide"
        class="guide-tour-root"
        role="dialog"
        aria-modal="true"
        aria-labelledby="beginner-guide-title"
      >
        <div class="guide-tour-blocker" @click.stop></div>
        <div
          class="guide-tour-spotlight"
          :class="{ 'is-ready': guidePositioned, 'is-pulsing': guideTargetFound }"
          :style="guideSpotlightStyle"
        ></div>
        <section
          ref="guideCardRef"
          class="guide-tour-card"
          :class="{ 'is-positioned': guideCardStyle }"
          :style="guideCardStyle || undefined"
        >
          <div class="guide-tour-head">
            <div class="guide-tour-progress" aria-label="新手指引步骤">
              <button
                v-for="(step, idx) in guideSteps"
                :key="step.key"
                type="button"
                class="guide-progress-dot"
                :class="{ active: idx === guideStepIndex, done: idx < guideStepIndex }"
                :aria-label="`第 ${idx + 1} 步：${step.title}`"
                :aria-current="idx === guideStepIndex ? 'step' : undefined"
                @click="goToGuideStep(idx)"
              >
                <span class="guide-progress-num">{{ idx + 1 }}</span>
                <span class="guide-progress-label">{{ step.shortTitle }}</span>
              </button>
            </div>
            <button type="button" class="guide-tour-close" aria-label="关闭新手指引" @click="closeBeginnerGuide">×</button>
          </div>
          <div class="guide-tour-body">
            <div class="guide-step-meta">
              <span class="guide-step-badge">步骤 {{ guideStepIndex + 1 }} / {{ guideSteps.length }}</span>
              <span
                v-if="currentGuideStep.tag"
                class="guide-step-tag"
                :class="{ optional: currentGuideStep.tagOptional }"
              >{{ currentGuideStep.tag }}</span>
            </div>
            <h2 id="beginner-guide-title" class="guide-tour-title">{{ currentGuideStep.title }}</h2>
            <p class="guide-tour-desc">{{ currentGuideStep.description }}</p>
            <ul class="guide-tour-points">
              <li v-for="(point, i) in currentGuideStep.points" :key="i">{{ point }}</li>
            </ul>
            <div class="guide-highlight-note">
              <span class="guide-highlight-icon" aria-hidden="true">◎</span>
              <span>高亮演示：{{ currentGuideStep.highlightLabel }}</span>
            </div>
            <div v-if="currentGuideStep.route" class="guide-tour-jump">
              <button type="button" class="guide-jump-btn" @click="goToGuideRoute(currentGuideStep.route)">
                {{ currentGuideStep.actionLabel }} →
              </button>
            </div>
          </div>
          <div class="guide-tour-footer">
            <div class="guide-tour-footer-left">
              <button type="button" class="guide-text-btn" @click="closeBeginnerGuide">跳过指引</button>
              <span class="guide-sep">·</span>
              <button type="button" class="guide-help-btn" @click="goToHelp">查看完整帮助</button>
            </div>
            <div class="guide-nav-btns">
              <button
                type="button"
                class="guide-btn guide-btn-secondary"
                :disabled="guideStepIndex === 0"
                @click="prevGuideStep"
              >上一步</button>
              <button
                v-if="guideStepIndex < guideSteps.length - 1"
                type="button"
                class="guide-btn guide-btn-primary"
                @click="nextGuideStep"
              >下一步</button>
              <button
                v-else
                type="button"
                class="guide-btn guide-btn-primary"
                @click="closeBeginnerGuide"
              >完成指引</button>
            </div>
          </div>
        </section>
      </div>
    </Transition>
  </div>
</template>

<script setup>
import { ref, computed, nextTick, watch, onMounted, onUnmounted } from 'vue'
import { useRouter } from 'vue-router'
import { useExamStore } from '@/stores/exam'
import { useToastStore } from '@/stores/toast'
import api from '@/api'
import Timer from '@/components/Timer.vue'
import StepContent from '@/components/StepContent.vue'

const router = useRouter()
const examStore = useExamStore()
const toast = useToastStore()

const timerRef = ref(null)
const stepContentRef = ref(null)

// 状态
const leftPanelCollapsed = ref(false)
const rightPanelCollapsed = ref(false)
const isProcessing = ref(false)  // 处理中状态，防止重复点击
const settings = ref({
  title: '',
  instituteLogo: null,
  collegeLogo: null,
  footerCopyright: ''
})

// 新手指引：题库为空（翻译题与专业题均为 0）时视为首次使用
const GUIDE_DISMISS_KEY = 'exam_beginner_guide_dismissed_v1'
const questionBankEmpty = ref(false)
const showBeginnerGuide = ref(false)

const guideSteps = [
  {
    key: 'editor',
    shortTitle: '准备题库',
    target: 'nav-editor',
    title: '准备题库（必做）',
    tag: '推荐先完成',
    description: '当前题库为空，先把题目录入系统，后续开始面试时才有题可抽。点击页头右上角高亮的「题库管理」即可进入。',
    points: [
      '手动添加：支持翻译题、专业题，专业题可设置科目与难度。',
      '批量导入：下载模板后一次导入多道题目，适合已有题库快速迁移。',
      'AI 批量添加：配置 AI 服务后生成题目，可逐题检查后再保存入库。'
    ],
    highlightLabel: '页头右上角「题库管理」入口',
    route: '/editor',
    actionLabel: '打开题库管理'
  },
  {
    key: 'settings',
    shortTitle: '检查设置',
    target: 'nav-settings',
    title: '检查面试流程与设置（可选）',
    tag: '可选',
    tagOptional: true,
    description: '点击高亮的「设置」，可以按本次复试要求调整面试流程和界面信息；不修改也可以直接使用系统默认配置。',
    points: [
      '面试流程：确认步骤顺序、每步倒计时以及抽题规则。',
      '页头页脚：修改页面标题、学校/学院 Logo 与页脚版权信息。',
      '如需 AI 出题，可在设置中的 AI 配置里填写模型服务地址与密钥。'
    ],
    highlightLabel: '页头右上角「设置」入口',
    route: '/settings',
    actionLabel: '打开设置'
  },
  {
    key: 'start',
    shortTitle: '开始考试',
    target: 'start-exam',
    title: '开始考试',
    description: '题库准备好后，回到首页点击高亮的「开始考试」。系统会自动分配考生编号，并进入正式面试流程。',
    points: [
      '按流程抽题、展示题目，右侧计时器可控制各步骤答题时间。',
      '使用下方按钮切换上一步 / 下一步，考生完成全部步骤后点击「完成考试」。',
      '如需重新开始当前考生，可在右侧「控制面板」中重置考试。'
    ],
    highlightLabel: '首页中央「开始考试」按钮',
    route: null
  },
  {
    key: 'export',
    shortTitle: '导出结果',
    target: 'nav-export',
    title: '导出面试结果',
    tag: '最后一步',
    description: '所有考生面试结束后，点击高亮的「导出」，集中查看成绩并生成可归档的结果文件。',
    points: [
      '查看考生列表、面试状态与各步骤成绩统计。',
      '支持导出 CSV 表格、HTML 记录或 PDF 报告，便于存档与复核。',
      '可按考生或考试状态筛选后再导出，避免导出无关数据。'
    ],
    highlightLabel: '页头右上角「导出」入口',
    route: '/export',
    actionLabel: '打开导出'
  }
]

const guideStepIndex = ref(0)
const guidePositioned = ref(false)
const guideTargetFound = ref(false)
const guideCardRef = ref(null)
const guideCardStyle = ref(null)
const guideRect = ref({ left: 0, top: 0, width: 0, height: 0 })
const currentGuideStep = computed(() => guideSteps[guideStepIndex.value] || guideSteps[0])
const guideSpotlightStyle = computed(() => ({
  left: `${guideRect.value.left}px`,
  top: `${guideRect.value.top}px`,
  width: `${guideRect.value.width}px`,
  height: `${guideRect.value.height}px`
}))

let previousBodyOverflow = ''

const clampNumber = (value, min, max) => Math.min(Math.max(value, min), max)

const updateGuidePosition = () => {
  if (!showBeginnerGuide.value) return
  const step = currentGuideStep.value
  const targetEl = step ? document.querySelector(`[data-guide="${step.target}"]`) : null
  const vw = window.innerWidth || document.documentElement.clientWidth
  const vh = window.innerHeight || document.documentElement.clientHeight
  let rect
  if (targetEl) {
    rect = targetEl.getBoundingClientRect()
    guideTargetFound.value = true
  } else {
    rect = { left: vw / 2 - 100, top: vh / 2 - 24, width: 200, height: 48 }
    guideTargetFound.value = false
  }
  const pad = 6
  guideRect.value = {
    left: Math.max(0, rect.left - pad),
    top: Math.max(0, rect.top - pad),
    width: rect.width + pad * 2,
    height: rect.height + pad * 2
  }
  nextTick(() => {
    if (!showBeginnerGuide.value) return
    const card = guideCardRef.value
    const cardW = card?.offsetWidth || Math.min(440, vw - 24)
    const cardH = card?.offsetHeight || 360
    const margin = 12
    const gap = 16
    const belowTop = rect.bottom + gap
    const aboveTop = rect.top - gap - cardH
    const centerLeft = clampNumber(rect.left + rect.width / 2 - cardW / 2, margin, Math.max(margin, vw - cardW - margin))
    const centerTop = clampNumber(rect.top + rect.height / 2 - cardH / 2, margin, Math.max(margin, vh - cardH - margin))
    const rightLeft = rect.right + gap
    const leftLeft = rect.left - gap - cardW
    let top
    let left
    if (belowTop + cardH <= vh - margin) {
      top = belowTop
      left = centerLeft
    } else if (aboveTop >= margin) {
      top = aboveTop
      left = centerLeft
    } else if (rightLeft + cardW <= vw - margin) {
      left = rightLeft
      top = centerTop
    } else if (leftLeft >= margin) {
      left = leftLeft
      top = centerTop
    } else {
      left = centerLeft
      top = centerTop
    }
    guideCardStyle.value = { left: `${left}px`, top: `${top}px` }
    guidePositioned.value = true
  })
}

const loadQuestionBankState = async () => {
  try {
    const response = await api.get('/exam-api/stats/overview')
    const questions = response?.data?.questions || {}
    const total = Number(questions?.professional?.total || 0) + Number(questions?.translation?.total || 0)
    questionBankEmpty.value = total === 0
    if (!questionBankEmpty.value) {
      showBeginnerGuide.value = false
      try { sessionStorage.removeItem(GUIDE_DISMISS_KEY) } catch (e) { /* ignore */ }
      return
    }
    let dismissed = false
    try { dismissed = sessionStorage.getItem(GUIDE_DISMISS_KEY) === '1' } catch (e) { /* ignore */ }
    if (!dismissed && !showBeginnerGuide.value) showBeginnerGuide.value = true
  } catch (error) {
    console.error('检查题库状态失败:', error)
  }
}

const openBeginnerGuide = () => {
  guideStepIndex.value = 0
  guideCardStyle.value = null
  guidePositioned.value = false
  showBeginnerGuide.value = true
}

const closeBeginnerGuide = () => {
  showBeginnerGuide.value = false
  guidePositioned.value = false
  try { sessionStorage.setItem(GUIDE_DISMISS_KEY, '1') } catch (e) { /* ignore */ }
}

const goToGuideStep = (idx) => {
  if (idx < 0 || idx >= guideSteps.length) return
  guideStepIndex.value = idx
  nextTick(updateGuidePosition)
}

const nextGuideStep = () => {
  if (guideStepIndex.value >= guideSteps.length - 1) {
    closeBeginnerGuide()
    return
  }
  goToGuideStep(guideStepIndex.value + 1)
}

const prevGuideStep = () => {
  if (guideStepIndex.value <= 0) return
  goToGuideStep(guideStepIndex.value - 1)
}

const navigateFromGuide = (route) => {
  closeBeginnerGuide()
  router.push(route).catch(() => {
    window.location.href = route
  })
}

const goToGuideRoute = (route) => {
  navigateFromGuide(route)
}

const goToHelp = () => {
  navigateFromGuide('/help')
}

watch(showBeginnerGuide, (visible) => {
  if (visible) {
    previousBodyOverflow = document.body.style.overflow
    document.body.style.overflow = 'hidden'
    guideStepIndex.value = 0
    guideCardStyle.value = null
    guidePositioned.value = false
    nextTick(updateGuidePosition)
  } else {
    document.body.style.overflow = previousBodyOverflow || ''
  }
})

// 步骤列表 - 从 store 的 stepInfos 加载
const steps = computed(() => {
  return examStore.stepInfos.map((step, index) => ({
    id: step.step_number || index + 1,
    name: step.title || `步骤 ${index + 1}`
  }))
})

// 状态文本
const statusText = computed(() => {
  const statusMap = {
    ready: '准备中',
    in_progress: '进行中',
    completed: '已完成'
  }
  return statusMap[examStore.examStatus] || '未知'
})

// 开始考试（自动创建下一个考生）
const startExam = async () => {
  try {
    const response = await api.post('/exam-api/students/next')
    if (response.success) {
      const studentNumber = response.data.studentNumber
      // 重置 isReset 标志，确保进度可以保存
      examStore.isReset = false
      await examStore.setStudent(studentNumber)
      examStore.examStatus = 'in_progress'
      examStore.startStepTimer()
      // 保存进度
      await examStore.saveProgress()
      toast.success(`考生 ${studentNumber} - 开始考试`)
    } else {
      toast.error(response.error || '开始考试失败')
    }
  } catch (error) {
    toast.error('开始考试失败: ' + error.message)
  }
}

// 下一个考生
const nextStudent = async () => {
  if (isProcessing.value) return  // 防止重复点击
  if (!confirm('确定要进入下一个考生的考试吗？')) {
    return
  }

  isProcessing.value = true
  try {
    // 重置当前考生的前端状态（不调用后端reset）
    examStore.currentStep = 1
    examStore.examStatus = 'ready'
    examStore.translationQuestion = null
    examStore.professionalQuestion = null
    examStore.currentTranslationQuestionId = null
    examStore.currentProfessionalQuestionId = null
    examStore.currentProfessionalSubject = ''
    examStore.usedQuestionIds = []
    examStore.isReset = false

    // 开始新的考试（会自动创建下一个考生）
    await startExam()
  } finally {
    isProcessing.value = false
  }
}

// 步骤导航
const goToStep = (stepId) => {
  if (stepId <= examStore.currentStep) {
    examStore.currentStep = stepId
    examStore.startStepTimer()
    examStore.saveProgress()
  }
}

const prevStep = () => {
  examStore.prevStep()
  examStore.saveProgress()
}

const nextStep = () => {
  if (isProcessing.value) return  // 防止重复点击

  isProcessing.value = true  // 禁用按钮

  examStore.nextStep()
  examStore.saveProgress()

  // 1秒后恢复按钮状态
  setTimeout(() => {
    isProcessing.value = false
  }, 1000)
}

const completeExam = async () => {
  // 调用后端API完成考试
  try {
    await api.post('/exam-api/complete', {
      studentNumber: examStore.currentStudent
    })
  } catch (error) {
    console.error('完成考试API调用失败:', error)
  }

  examStore.examStatus = 'completed'
  examStore.currentStep = examStore.totalSteps
  await examStore.saveProgress()
  toast.success('考试已完成！')
}

const resetExam = async () => {
  if (isProcessing.value) return  // 防止重复点击
  if (!confirm('确定要重置考试吗？这将清除所有考试数据！')) {
    return
  }

  isProcessing.value = true
  try {
    const result = await examStore.resetExam()
    if (result.success) {
      toast.success('系统已完全重置')
    } else {
      toast.error('重置失败: ' + (result.error || '未知错误'))
    }
  } finally {
    isProcessing.value = false
  }
}

// 加载设置
const loadSettings = async () => {
  try {
    const response = await api.get('/api/header-settings')
    if (response.success) {
      settings.value = response.data
    }
  } catch (error) {
    console.error('加载设置失败:', error)
  }
}

// 页面加载时恢复考试进度
const restoreExamProgress = async () => {
  const hasProgress = await examStore.loadProgress()
  if (hasProgress) {
    toast.success(`已恢复考生 ${examStore.currentStudent} 的考试进度`)
  }
}

// 自动保存进度（每30秒）
let autoSaveInterval = null
const startAutoSave = () => {
  if (autoSaveInterval) clearInterval(autoSaveInterval)
  autoSaveInterval = setInterval(() => {
    if (examStore.examStatus === 'in_progress') {
      examStore.saveProgress()
    }
  }, 30000) // 30秒保存一次
}

// 页面关闭时不保存进度
// 进度保存依赖：用户操作时主动保存

// 键盘快捷键
const handleKeydown = (e) => {
  // 忽略输入框中的按键
  if (e.target.tagName === 'INPUT' || e.target.tagName === 'TEXTAREA') return

  // 新手指引打开时，仅处理 Esc 退出及左右方向键切换步骤，避免误触发考试快捷键
  if (showBeginnerGuide.value) {
    if (e.code === 'Escape') {
      e.preventDefault()
      closeBeginnerGuide()
    } else if (e.code === 'ArrowRight') {
      e.preventDefault()
      nextGuideStep()
    } else if (e.code === 'ArrowLeft') {
      e.preventDefault()
      prevGuideStep()
    }
    return
  }

  // Space: 开始考试
  if (e.code === 'Space' && !examStore.currentStudent) {
    e.preventDefault()
    startExam()
    return
  }

  // ArrowLeft: 上一步
  if (e.code === 'ArrowLeft' && examStore.currentStep > 1) {
    e.preventDefault()
    prevStep()
    return
  }

  // ArrowRight: 下一步
  if (e.code === 'ArrowRight' && examStore.currentStep < examStore.totalSteps && !isProcessing.value) {
    e.preventDefault()
    nextStep()
    return
  }

  // D: 抽取题目（步骤3或4）
  if (e.code === 'KeyD' && (examStore.currentStep === 3 || examStore.currentStep === 4)) {
    e.preventDefault()
    if (stepContentRef.value) {
      stepContentRef.value.startDraw()
    }
    return
  }

  // T: 开始计时
  if (e.code === 'KeyT' && !examStore.timer.isRunning && examStore.timer.remainingTime > 0) {
    e.preventDefault()
    if (timerRef.value) {
      timerRef.value.start()
    }
    return
  }

  // P: 暂停计时
  if (e.code === 'KeyP' && examStore.timer.isRunning) {
    e.preventDefault()
    if (timerRef.value) {
      timerRef.value.pause()
    }
    return
  }

  // R: 重置计时
  if (e.code === 'KeyR') {
    e.preventDefault()
    if (timerRef.value) {
      timerRef.value.reset()
    }
    return
  }

  // Ctrl+Enter: 完成考试
  if (e.code === 'Enter' && e.ctrlKey) {
    e.preventDefault()
    completeExam()
    return
  }
}

onMounted(() => {
  loadSettings()
  examStore.loadStepSettings()
  restoreExamProgress()
  loadQuestionBankState()
  window.addEventListener('keydown', handleKeydown)
  window.addEventListener('focus', loadQuestionBankState)
  window.addEventListener('resize', updateGuidePosition)
  window.addEventListener('scroll', updateGuidePosition, true)
})

onUnmounted(() => {
  window.removeEventListener('keydown', handleKeydown)
  window.removeEventListener('focus', loadQuestionBankState)
  window.removeEventListener('resize', updateGuidePosition)
  window.removeEventListener('scroll', updateGuidePosition, true)
  document.body.style.overflow = previousBodyOverflow || ''
})
</script>

<style scoped>
.exam-page {
  display: flex;
  flex-direction: column;
  min-height: 100vh;
  background: #f8fafc;
}

/* 顶部栏 */
.header {
  background: #ffffff;
  border-bottom: 1px solid #e2e8f0;
  padding: 15px 20px;
  flex-shrink: 0;
}

.header-content {
  display: flex;
  align-items: center;
  justify-content: space-between;
  max-width: 1400px;
  margin: 0 auto;
}

.header-logos {
  display: flex;
  gap: 15px;
}

.logo {
  height: 45px;
  object-fit: contain;
}

.header-title {
  font-size: 1.8rem;
  color: #0f172a;
  margin: 0;
  font-family: var(--font-serif, "Noto Serif SC", serif);
}

.header-controls {
  display: flex;
  gap: 10px;
  align-items: center;
}

.current-student {
  color: #6b7280;
  font-size: 14px;
}

.nav-btn {
  padding: 8px 16px;
  background: #f1f5f9;
  color: #0f172a;
  text-decoration: none;
  border-radius: 6px;
  font-size: 14px;
  border: none;
  transition: all 0.2s cubic-bezier(0.4, 0, 0.2, 1);
}

.nav-btn:hover {
  background: #e2e8f0;
}

/* 主内容区 */
.main-content {
  display: flex;
  flex: 1;
  overflow: hidden;
}

/* 侧边栏 */
.left-panel,
.right-panel {
  width: clamp(180px, 20vw, 250px);
  min-width: 0;
  background: #fff;
  border-right: 1px solid #e2e8f0;
  position: relative;
  transition: width 0.3s cubic-bezier(0.4, 0, 0.2, 1),
              opacity 0.3s ease;
}

.left-panel.collapsed,
.right-panel.collapsed {
  width: 0;
  overflow: hidden;
}

.right-panel {
  border-right: none;
  border-left: 1px solid #e2e8f0;
}

.panel-toggle {
  position: absolute;
  top: 50%;
  transform: translateY(-50%);
  width: 44px;
  height: 44px;
  min-width: 44px;
  min-height: 44px;
  background: #f0f0f0;
  border: 1px solid #ccc;
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 14px;
  border-radius: 8px;
  transition: background-color 0.2s, transform 0.2s;
  z-index: 10;
}

.panel-toggle:hover {
  background: #e0e0e0;
}

.panel-toggle:active {
  transform: translateY(-50%) scale(0.95);
}

.left-panel .panel-toggle {
  right: -22px;
}

.right-panel .panel-toggle {
  left: -22px;
}

/* 移动端适配 */
@media (max-width: 768px) {
  .main-content {
    flex-direction: column;
  }

  .left-panel,
  .right-panel {
    width: 100%;
    max-height: 30vh;
    border-right: none;
    border-left: none;
    border-bottom: 1px solid #e2e8f0;
  }

  .right-panel {
    border-top: 1px solid #e2e8f0;
    border-bottom: none;
  }

  .left-panel.collapsed,
  .right-panel.collapsed {
    width: 100%;
    height: auto;
    min-height: 44px;
    overflow: visible;
  }

  .left-panel .panel-toggle,
  .right-panel .panel-toggle {
    position: relative;
    top: auto;
    left: auto;
    right: auto;
    transform: none;
    margin: 8px;
  }

  .left-panel.collapsed .panel-toggle,
  .right-panel.collapsed .panel-toggle {
    position: absolute;
    top: 0;
    right: 0;
  }
}

.panel-content {
  padding: 15px;
}

.panel-content h3 {
  margin: 0 0 15px;
  font-size: 16px;
  color: #333;
}

/* 步骤列表 */
.step-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.step-item {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 12px;
  border-radius: 8px;
  cursor: pointer;
  border: 2px solid transparent;
  transition: all 0.3s cubic-bezier(0.4, 0, 0.2, 1);
}

.step-item:hover {
  background: #f1f5f9;
}

.step-item.active {
  border-color: var(--color-accent, #d97706);
  background: linear-gradient(135deg, #fffbeb 0%, #fef3c7 100%);
  box-shadow: 0 0 20px rgba(217, 119, 6, 0.15);
}

.step-item.completed {
  background: #ecfdf5;
  border-color: var(--color-success, #059669);
}

.step-number {
  width: 32px;
  height: 32px;
  border-radius: 50%;
  background: #e2e8f0;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 13px;
  font-weight: 600;
}

.step-item.active .step-number {
  background: var(--color-accent, #d97706);
  color: white;
}

.step-item.completed .step-number {
  background: var(--color-success, #059669);
  color: white;
}

.step-name {
  font-size: 14px;
}

/* 中间内容区 */
.center-panel {
  flex: 1;
  padding: 20px;
  display: flex;
  flex-direction: column;
  overflow: auto;
}

.student-input-area {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  flex: 1;
}

.start-card {
  background: white;
  border-radius: 16px;
  padding: 48px 64px;
  text-align: center;
  box-shadow: 0 4px 24px rgba(0, 0, 0, 0.08);
  border: 1px solid var(--color-border, #e2e8f0);
  animation: fadeInUp 0.5s ease-out;
}

@keyframes fadeInUp {
  from {
    opacity: 0;
    transform: translateY(20px);
  }
  to {
    opacity: 1;
    transform: translateY(0);
  }
}

.start-card h2 {
  font-family: var(--font-serif, "Noto Serif SC", serif);
  font-size: 28px;
  font-weight: 700;
  color: var(--color-text-primary, #0f172a);
  margin-bottom: 12px;
}

.start-card .subtitle {
  color: var(--color-text-secondary, #475569);
  margin-bottom: 32px;
}

.input-group {
  display: flex;
  gap: 10px;
  margin-top: 20px;
}

.student-input {
  padding: 12px 20px;
  font-size: 18px;
  border: 2px solid #e2e8f0;
  border-radius: 8px;
  width: 300px;
  outline: none;
  transition: border-color 0.2s;
}

.student-input:focus {
  border-color: var(--color-primary, #0f172a);
}

.start-btn, .load-btn {
  padding: 14px 48px;
  background: var(--color-primary, #0f172a);
  color: white;
  border: none;
  border-radius: 8px;
  font-size: 16px;
  font-weight: 600;
  cursor: pointer;
  transition: all 0.2s cubic-bezier(0.4, 0, 0.2, 1);
}

.start-btn:hover, .load-btn:hover {
  background: var(--color-primary-hover, #1e293b);
  transform: translateY(-2px);
  box-shadow: 0 8px 20px rgba(15, 23, 42, 0.2);
}

.start-btn:active, .load-btn:active {
  transform: scale(0.98);
}

.subtitle {
  color: #666;
  margin-bottom: 20px;
}

/* 下一个考生按钮 */
.next-student-section {
  margin-top: 20px;
  padding: 20px;
  background: #e8f5e9;
  border-radius: 8px;
  text-align: center;
}

.next-tip {
  color: #2e7d32;
  margin-bottom: 15px;
  font-size: 16px;
}

.next-student-btn {
  padding: 12px 30px;
  background: #4caf50;
  color: white;
  border: none;
  border-radius: 8px;
  font-size: 16px;
  cursor: pointer;
  transition: all 0.2s;
}

.next-student-btn:hover {
  background: #388e3c;
}

/* 考试内容区 */
.exam-content {
  display: flex;
  flex-direction: column;
  flex: 1;
}

.step-header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  margin-bottom: 20px;
}

.step-header h2 {
  margin: 0;
  color: #1f2937;
}

.step-content {
  flex: 1;
  overflow-y: auto;
}

.step-controls {
  display: flex;
  justify-content: center;
  gap: 20px;
  padding-top: 20px;
  margin-top: auto;
}

.control-btn {
  padding: 12px 24px;
  border: none;
  border-radius: 8px;
  font-size: 16px;
  cursor: pointer;
  transition: all 0.2s cubic-bezier(0.4, 0, 0.2, 1);
}

.control-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.control-btn:active:not(:disabled) {
  transform: translateY(-1px);
}

.control-btn.prev {
  background: #6c757d;
  color: white;
}

.control-btn.next {
  background: var(--color-primary, #0f172a);
  color: white;
}

.control-btn.complete {
  background: var(--color-success, #059669);
  color: white;
}

.control-btn:hover:not(:disabled) {
  opacity: 0.9;
  transform: translateY(-2px);
}

/* 控制面板 */
.control-section {
  margin-bottom: 20px;
}

.control-section h4 {
  margin: 0 0 10px;
  font-size: 14px;
  color: #6b7280;
}

.status-badge {
  padding: 6px 14px;
  border-radius: 20px;
  font-size: 13px;
  font-weight: 500;
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.status-badge.ready {
  background: #fef3c7;
  color: #92400e;
}

.status-badge.in_progress {
  background: #dbeafe;
  color: #1e40af;
}

.status-badge.completed {
  background: #d1fae5;
  color: #065f46;
}

.quick-btn {
  width: 100%;
  padding: 10px;
  border: none;
  border-radius: 6px;
  cursor: pointer;
  font-size: 14px;
  transition: all 0.2s;
}

.quick-btn.danger {
  background: #fee2e2;
  color: #dc2626;
}

.quick-btn.danger:hover {
  background: #fecaca;
}

/* 底部 */
.footer {
  text-align: center;
  padding: 15px;
  background: #fff;
  border-top: 1px solid #e5e7eb;
  color: #6b7280;
  font-size: 14px;
}

.panel-content h3 {
  margin: 0 0 15px;
  font-size: 16px;
  color: #333;
}

/* 步骤列表 */
.step-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.step-item {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 10px;
  border-radius: 8px;
  cursor: pointer;
  transition: all 0.2s;
}

.step-item:hover {
  background: #f3f4f6;
}

.step-item.active {
  background: var(--primary-color, #007bff);
  color: white;
}

.step-item.completed {
  background: #d1fae5;
}

.step-number {
  width: 24px;
  height: 24px;
  border-radius: 50%;
  background: #e5e7eb;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 12px;
}

.step-item.active .step-number {
  background: white;
  color: var(--primary-color, #007bff);
}

.step-item.completed .step-number {
  background: #10b981;
  color: white;
}

.step-name {
  font-size: 14px;
}

/* 中间内容区 */
.center-panel {
  flex: 1;
  padding: 20px;
  display: flex;
  flex-direction: column;
  overflow: auto;
}

.student-input-area {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  flex: 1;
}

.student-input-area h2 {
  color: #1f2937;
  margin-bottom: 10px;
}

.input-group {
  display: flex;
  gap: 10px;
  margin-top: 20px;
}

.student-input {
  padding: 12px 20px;
  font-size: 18px;
  border: 2px solid #e5e7eb;
  border-radius: 8px;
  width: 300px;
  outline: none;
  transition: border-color 0.2s;
}

.student-input:focus {
  border-color: var(--primary-color, #007bff);
}

.load-btn {
  padding: 12px 30px;
  background: var(--primary-color, #007bff);
  color: white;
  border: none;
  border-radius: 8px;
  font-size: 16px;
  cursor: pointer;
  transition: all 0.2s;
}

.load-btn:hover {
  background: #0056b3;
}

.subtitle {
  color: #666;
  margin-bottom: 20px;
}

/* 下一个考生按钮 */
.next-student-section {
  margin-top: 20px;
  padding: 20px;
  background: #e8f5e9;
  border-radius: 8px;
  text-align: center;
}

.next-tip {
  color: #2e7d32;
  margin-bottom: 15px;
  font-size: 16px;
}

.next-student-btn {
  padding: 12px 30px;
  background: #4caf50;
  color: white;
  border: none;
  border-radius: 8px;
  font-size: 16px;
  cursor: pointer;
  transition: all 0.2s;
}

.next-student-btn:hover {
  background: #388e3c;
}

/* 考试内容区 */
.exam-content {
  display: flex;
  flex-direction: column;
  flex: 1;
}

.step-header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  margin-bottom: 20px;
}

.step-header h2 {
  margin: 0;
  color: #1f2937;
}

.step-content {
  flex: 1;
  overflow-y: auto;
}

.step-controls {
  display: flex;
  justify-content: center;
  gap: 20px;
  padding-top: 20px;
  margin-top: auto;
}

.control-btn {
  padding: 12px 24px;
  border: none;
  border-radius: 8px;
  font-size: 16px;
  cursor: pointer;
  transition: all 0.2s;
}

.control-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.control-btn.prev {
  background: #6c757d;
  color: white;
}

.control-btn.next {
  background: var(--primary-color, #007bff);
  color: white;
}

.control-btn.complete {
  background: var(--success-color, #28a745);
  color: white;
}

.control-btn:hover:not(:disabled) {
  opacity: 0.9;
  transform: translateY(-2px);
}

/* 控制面板 */
.control-section {
  margin-bottom: 20px;
}

.control-section h4 {
  margin: 0 0 10px;
  font-size: 14px;
  color: #6b7280;
}

.status-badge {
  padding: 6px 12px;
  border-radius: 20px;
  font-size: 12px;
  font-weight: 500;
}

.status-badge.ready {
  background: #fef3c7;
  color: #92400e;
}

.status-badge.in_progress {
  background: #dbeafe;
  color: #1e40af;
}

.status-badge.completed {
  background: #d1fae5;
  color: #065f46;
}

.quick-btn {
  width: 100%;
  padding: 10px;
  border: none;
  border-radius: 6px;
  cursor: pointer;
  font-size: 14px;
  transition: all 0.2s;
}

.quick-btn.danger {
  background: #fee2e2;
  color: #dc2626;
}

.quick-btn.danger:hover {
  background: #fecaca;
}

/* 底部 */
.footer {
  text-align: center;
  padding: 15px;
  background: #fff;
  border-top: 1px solid #e5e7eb;
  color: #6b7280;
  font-size: 14px;
}

/* ===== 首次使用新手指引 ===== */
.first-use-hint {
  margin: -8px 0 18px;
  font-size: 14px;
  color: #64748b;
}

.guide-link {
  border: none;
  background: none;
  padding: 0 2px;
  color: #b45309;
  font-size: inherit;
  font-weight: 600;
  cursor: pointer;
  text-decoration: underline;
  text-underline-offset: 3px;
}

.guide-link:hover {
  color: #92400e;
}

.guide-tour-root {
  position: fixed;
  inset: 0;
  z-index: 2000;
}

.guide-tour-blocker {
  position: fixed;
  inset: 0;
  z-index: 0;
  cursor: default;
}

.guide-tour-spotlight {
  position: fixed;
  z-index: 1;
  border-radius: 10px;
  pointer-events: none;
  opacity: 0;
  box-shadow:
    0 0 0 9999px rgba(15, 23, 42, 0.72),
    0 0 0 2px rgba(251, 191, 36, 0.95),
    0 0 0 5px rgba(251, 191, 36, 0.25),
    0 0 26px rgba(251, 191, 36, 0.65);
  transition:
    left 0.25s cubic-bezier(0.4, 0, 0.2, 1),
    top 0.25s cubic-bezier(0.4, 0, 0.2, 1),
    width 0.25s cubic-bezier(0.4, 0, 0.2, 1),
    height 0.25s cubic-bezier(0.4, 0, 0.2, 1),
    opacity 0.15s ease;
}

.guide-tour-spotlight.is-ready {
  opacity: 1;
}

.guide-tour-spotlight.is-pulsing::after {
  content: '';
  position: absolute;
  inset: -6px;
  border-radius: 14px;
  border: 2px solid rgba(251, 191, 36, 0.8);
  animation: guidePulse 1.8s ease-out infinite;
  pointer-events: none;
}

@keyframes guidePulse {
  0% {
    transform: scale(1);
    opacity: 0.9;
  }
  70% {
    transform: scale(1.12);
    opacity: 0;
  }
  100% {
    opacity: 0;
  }
}

.guide-tour-card {
  position: fixed;
  left: 50%;
  top: 50%;
  transform: translate(-50%, -50%);
  z-index: 2;
  width: min(440px, calc(100vw - 24px));
  max-height: calc(100vh - 24px);
  overflow-y: auto;
  background: #fff;
  border-radius: 16px;
  box-shadow:
    0 20px 60px rgba(15, 23, 42, 0.32),
    0 0 0 1px rgba(15, 23, 42, 0.08);
  opacity: 0;
}

.guide-tour-card.is-positioned {
  opacity: 1;
  transform: none;
  transition: left 0.25s cubic-bezier(0.4, 0, 0.2, 1), top 0.25s cubic-bezier(0.4, 0, 0.2, 1), opacity 0.15s ease;
}

.guide-tour-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 10px;
  padding: 16px 18px 0;
}

.guide-tour-progress {
  display: flex;
  flex: 1;
  flex-wrap: wrap;
  gap: 6px;
}

.guide-progress-dot {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 3px 8px 3px 3px;
  border: 1px solid #e2e8f0;
  border-radius: 999px;
  background: #f8fafc;
  color: #64748b;
  font-size: 11px;
  font-weight: 600;
  cursor: pointer;
  transition: all 0.2s;
}

.guide-progress-dot:hover {
  border-color: #cbd5e1;
  background: #fff;
}

.guide-progress-num {
  width: 20px;
  height: 20px;
  border-radius: 50%;
  background: #e2e8f0;
  color: #475569;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-size: 11px;
  font-weight: 700;
}

.guide-progress-dot.done {
  color: #0f172a;
  border-color: #cbd5e1;
  background: #fff;
}

.guide-progress-dot.done .guide-progress-num {
  background: #0f172a;
  color: #fff;
}

.guide-progress-dot.active {
  border-color: #f59e0b;
  background: #fffbeb;
  color: #92400e;
  box-shadow: 0 0 0 3px rgba(245, 158, 11, 0.12);
}

.guide-progress-dot.active .guide-progress-num {
  background: #d97706;
  color: #fff;
}

.guide-tour-close {
  flex: 0 0 28px;
  width: 28px;
  height: 28px;
  border: none;
  border-radius: 50%;
  background: #f1f5f9;
  color: #475569;
  font-size: 20px;
  line-height: 1;
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: all 0.2s;
}

.guide-tour-close:hover {
  background: #e2e8f0;
  color: #0f172a;
}

.guide-tour-body {
  padding: 14px 18px 16px;
}

.guide-step-meta {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 6px;
}

.guide-step-badge {
  display: inline-flex;
  align-items: center;
  padding: 3px 9px;
  border-radius: 999px;
  background: #0f172a;
  color: #fff;
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.4px;
}

.guide-step-tag {
  padding: 2px 8px;
  border-radius: 999px;
  background: #fef3c7;
  color: #92400e;
  font-size: 11px;
  font-weight: 600;
}

.guide-step-tag.optional {
  background: #e2e8f0;
  color: #475569;
}

.guide-tour-title {
  margin: 0 0 8px;
  font-family: var(--font-serif, "Noto Serif SC", serif);
  font-size: 20px;
  line-height: 1.35;
  font-weight: 700;
  color: #0f172a;
}

.guide-tour-desc {
  margin: 0 0 10px;
  font-size: 13px;
  line-height: 1.7;
  color: #475569;
}

.guide-tour-points {
  margin: 0;
  padding: 0;
  list-style: none;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.guide-tour-points li {
  position: relative;
  padding-left: 16px;
  font-size: 12.5px;
  line-height: 1.65;
  color: #334155;
}

.guide-tour-points li::before {
  content: '';
  position: absolute;
  left: 3px;
  top: 8px;
  width: 5px;
  height: 5px;
  border-radius: 50%;
  background: #d97706;
}

.guide-highlight-note {
  margin-top: 12px;
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 8px 10px;
  border-radius: 8px;
  background: #fffbeb;
  border: 1px solid #fde68a;
  color: #92400e;
  font-size: 12px;
  line-height: 1.5;
}

.guide-highlight-icon {
  font-size: 14px;
}

.guide-tour-jump {
  margin-top: 10px;
}

.guide-jump-btn {
  border: none;
  background: none;
  padding: 2px 0;
  color: #b45309;
  font-size: 13px;
  font-weight: 700;
  cursor: pointer;
}

.guide-jump-btn:hover {
  color: #92400e;
  text-decoration: underline;
  text-underline-offset: 3px;
}

.guide-tour-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  flex-wrap: wrap;
  padding: 12px 18px 16px;
  border-top: 1px solid #f1f5f9;
}

.guide-tour-footer-left {
  display: flex;
  align-items: center;
  gap: 6px;
}

.guide-text-btn {
  border: none;
  background: none;
  padding: 4px 2px;
  color: #64748b;
  font-size: 12px;
  cursor: pointer;
}

.guide-text-btn:hover {
  color: #0f172a;
}

.guide-help-btn {
  border: 1px solid #cbd5e1;
  background: #fff;
  padding: 5px 10px;
  border-radius: 7px;
  color: #334155;
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
  transition: all 0.2s;
}

.guide-help-btn:hover {
  border-color: #94a3b8;
  color: #0f172a;
  background: #f8fafc;
}

.guide-sep {
  color: #cbd5e1;
  font-size: 12px;
}

.guide-nav-btns {
  display: flex;
  gap: 8px;
  margin-left: auto;
}

.guide-btn {
  padding: 8px 18px;
  border-radius: 8px;
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
  border: 1px solid transparent;
  transition: all 0.2s;
}

.guide-btn:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.guide-btn-primary {
  background: #0f172a;
  color: #fff;
}

.guide-btn-primary:hover:not(:disabled) {
  background: #1e293b;
  transform: translateY(-1px);
  box-shadow: 0 6px 14px rgba(15, 23, 42, 0.2);
}

.guide-btn-secondary {
  background: #fff;
  color: #0f172a;
  border-color: #cbd5e1;
}

.guide-btn-secondary:hover:not(:disabled) {
  background: #f1f5f9;
  border-color: #94a3b8;
}

.guide-fade-enter-active,
.guide-fade-leave-active {
  transition: opacity 0.18s ease;
}

.guide-fade-enter-from,
.guide-fade-leave-to {
  opacity: 0;
}

@media (max-width: 560px) {
  .guide-tour-head {
    padding: 12px 14px 0;
  }

  .guide-tour-body {
    padding: 10px 14px 12px;
  }

  .guide-tour-footer {
    padding: 10px 14px 12px;
  }

  .guide-progress-label {
    display: none;
  }

  .guide-progress-dot {
    padding: 3px;
  }

  .guide-tour-title {
    font-size: 18px;
  }
}
</style>