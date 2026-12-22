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
          <a href="/editor" target="_blank" class="nav-btn">题库管理</a>
          <a href="/export" target="_blank" class="nav-btn">导出</a>
          <a href="/settings" target="_blank" class="nav-btn">设置</a>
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
          <button @click="startExam" :disabled="isProcessing" class="load-btn">开始考试</button>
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

    <!-- 首次使用新手指引（题库为空时自动弹出） -->
    <Transition name="guide-fade">
      <div v-if="showBeginnerGuide" class="guide-overlay" @click.self="closeBeginnerGuide">
        <section class="guide-modal" role="dialog" aria-modal="true" aria-labelledby="beginner-guide-title">
          <button type="button" class="guide-close" aria-label="关闭新手指引" @click="closeBeginnerGuide">×</button>
          <div class="guide-hero">
            <span class="guide-eyebrow">首次使用 · 新手指引</span>
            <h2 id="beginner-guide-title">欢迎使用研究生复试管理系统</h2>
            <p>当前题库还是空的。按下面 4 步完成准备，就可以开始第一场面试了。</p>
          </div>
          <div class="guide-body">
            <ol class="guide-steps">
              <li class="guide-step">
                <span class="guide-step-num">01</span>
                <div>
                  <h3>准备题库 <span class="guide-tag">推荐先完成</span></h3>
                  <p>进入「题库管理」手动添加翻译题 / 专业题，或使用「批量导入」「AI 批量添加」快速建立题库，并按科目管理专业题。</p>
                </div>
              </li>
              <li class="guide-step">
                <span class="guide-step-num">02</span>
                <div>
                  <h3>检查面试流程 <span class="guide-tag optional">可选</span></h3>
                  <p>在「设置」中确认面试步骤、各步骤倒计时、页头标题与 Logo；系统已提供默认流程，可直接使用。</p>
                </div>
              </li>
              <li class="guide-step">
                <span class="guide-step-num">03</span>
                <div>
                  <h3>开始面试</h3>
                  <p>回到首页点击「开始考试」，系统会自动分配考生编号；在抽题步骤抽取题目并计时。</p>
                </div>
              </li>
              <li class="guide-step">
                <span class="guide-step-num">04</span>
                <div>
                  <h3>导出面试结果</h3>
                  <p>面试结束后前往「导出」，查看考生统计并导出 CSV、HTML 或 PDF 报告。</p>
                </div>
              </li>
            </ol>
            <p class="guide-tip">添加题目后本指引会自动消失；之后仍可在首页点击「新手指引」再次查看。</p>
            <div class="guide-actions">
              <button type="button" class="guide-btn guide-btn-primary" @click="goToQuestionBank">去题库管理</button>
              <button type="button" class="guide-btn guide-btn-secondary" @click="goToHelp">查看完整帮助</button>
              <button type="button" class="guide-btn guide-btn-ghost" @click="closeBeginnerGuide">先浏览一下</button>
            </div>
          </div>
        </section>
      </div>
    </Transition>
  </div>
</template>

<script setup>
import { ref, computed, onMounted, onUnmounted } from 'vue'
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
    if (!dismissed) showBeginnerGuide.value = true
  } catch (error) {
    console.error('检查题库状态失败:', error)
  }
}

const openBeginnerGuide = () => {
  showBeginnerGuide.value = true
}

const closeBeginnerGuide = () => {
  showBeginnerGuide.value = false
  try { sessionStorage.setItem(GUIDE_DISMISS_KEY, '1') } catch (e) { /* ignore */ }
}

const goToQuestionBank = () => {
  showBeginnerGuide.value = false
  router.push('/editor')
}

const goToHelp = () => {
  showBeginnerGuide.value = false
  router.push('/help')
}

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

  // 新手指引打开时，仅处理 Esc 关闭，避免误触发考试快捷键
  if (showBeginnerGuide.value) {
    if (e.code === 'Escape') {
      e.preventDefault()
      closeBeginnerGuide()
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
})

onUnmounted(() => {
  window.removeEventListener('keydown', handleKeydown)
  window.removeEventListener('focus', loadQuestionBankState)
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

.guide-overlay {
  position: fixed;
  inset: 0;
  z-index: 2000;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 24px;
  background: rgba(15, 23, 42, 0.58);
  backdrop-filter: blur(3px);
}

.guide-modal {
  position: relative;
  width: min(720px, 100%);
  max-height: calc(100vh - 48px);
  overflow-y: auto;
  background: #fff;
  border-radius: 18px;
  box-shadow: 0 24px 70px rgba(15, 23, 42, 0.32);
  animation: guidePop 0.24s ease-out;
}

@keyframes guidePop {
  from {
    opacity: 0;
    transform: translateY(12px) scale(0.98);
  }
  to {
    opacity: 1;
    transform: translateY(0) scale(1);
  }
}

.guide-close {
  position: absolute;
  top: 14px;
  right: 16px;
  z-index: 2;
  width: 34px;
  height: 34px;
  border: none;
  border-radius: 50%;
  background: rgba(255, 255, 255, 0.14);
  color: #fff;
  font-size: 22px;
  line-height: 1;
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: background 0.2s;
}

.guide-close:hover {
  background: rgba(255, 255, 255, 0.28);
}

.guide-hero {
  position: relative;
  padding: 28px 32px 24px;
  background: linear-gradient(135deg, #0f172a 0%, #1e293b 65%, #334155 100%);
  color: #fff;
  border-radius: 18px 18px 0 0;
  overflow: hidden;
}

.guide-hero::after {
  content: '';
  position: absolute;
  right: -40px;
  top: -50px;
  width: 180px;
  height: 180px;
  border-radius: 50%;
  background: rgba(217, 119, 6, 0.18);
  pointer-events: none;
}

.guide-eyebrow {
  display: inline-flex;
  align-items: center;
  padding: 4px 12px;
  border-radius: 999px;
  background: rgba(217, 119, 6, 0.22);
  color: #fcd34d;
  font-size: 12px;
  font-weight: 600;
  letter-spacing: 0.5px;
}

.guide-hero h2 {
  position: relative;
  z-index: 1;
  margin: 14px 0 8px;
  font-size: 24px;
  font-family: var(--font-serif, "Noto Serif SC", serif);
}

.guide-hero p {
  position: relative;
  z-index: 1;
  margin: 0;
  color: #cbd5e1;
  font-size: 14px;
  line-height: 1.7;
}

.guide-body {
  padding: 24px 32px 26px;
}

.guide-steps {
  list-style: none;
  margin: 0;
  padding: 0;
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 14px;
}

.guide-step {
  display: flex;
  gap: 12px;
  padding: 15px 16px;
  background: #f8fafc;
  border: 1px solid #e2e8f0;
  border-radius: 12px;
}

.guide-step-num {
  flex: 0 0 30px;
  width: 30px;
  height: 30px;
  border-radius: 9px;
  background: #0f172a;
  color: #fff;
  font-size: 13px;
  font-weight: 700;
  display: flex;
  align-items: center;
  justify-content: center;
}

.guide-step h3 {
  margin: 2px 0 6px;
  font-size: 15px;
  color: #0f172a;
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.guide-tag {
  padding: 2px 7px;
  border-radius: 999px;
  background: #fef3c7;
  color: #92400e;
  font-size: 11px;
  font-weight: 600;
}

.guide-tag.optional {
  background: #e2e8f0;
  color: #475569;
}

.guide-step p {
  margin: 0;
  font-size: 13px;
  line-height: 1.65;
  color: #64748b;
}

.guide-tip {
  margin: 16px 0 0;
  padding: 10px 14px;
  border-radius: 9px;
  background: #fffbeb;
  border: 1px solid #fde68a;
  color: #92400e;
  font-size: 12px;
  line-height: 1.6;
}

.guide-actions {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-top: 20px;
  flex-wrap: wrap;
}

.guide-btn {
  padding: 11px 22px;
  border-radius: 9px;
  font-size: 14px;
  font-weight: 600;
  cursor: pointer;
  border: 1px solid transparent;
  transition: all 0.2s;
}

.guide-btn-primary {
  background: #0f172a;
  color: #fff;
}

.guide-btn-primary:hover {
  background: #1e293b;
  transform: translateY(-1px);
  box-shadow: 0 6px 14px rgba(15, 23, 42, 0.2);
}

.guide-btn-secondary {
  background: #fff;
  color: #0f172a;
  border-color: #cbd5e1;
}

.guide-btn-secondary:hover {
  background: #f1f5f9;
  border-color: #94a3b8;
}

.guide-btn-ghost {
  margin-left: auto;
  padding: 11px 12px;
  background: transparent;
  color: #64748b;
}

.guide-btn-ghost:hover {
  color: #0f172a;
  background: #f1f5f9;
}

.guide-fade-enter-active,
.guide-fade-leave-active {
  transition: opacity 0.2s ease;
}

.guide-fade-enter-from,
.guide-fade-leave-to {
  opacity: 0;
}

@media (max-width: 640px) {
  .guide-overlay {
    padding: 12px;
  }

  .guide-modal {
    max-height: calc(100vh - 24px);
    border-radius: 14px;
  }

  .guide-hero {
    padding: 22px 20px 18px;
    border-radius: 14px 14px 0 0;
  }

  .guide-hero h2 {
    font-size: 20px;
  }

  .guide-body {
    padding: 18px 20px 20px;
  }

  .guide-steps {
    grid-template-columns: 1fr;
  }

  .guide-btn-ghost {
    margin-left: 0;
  }
}
</style>
