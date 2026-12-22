<template>
  <div class="step-content-wrapper">
    <!-- 步骤 1 -->
    <div v-if="step === 1" class="step-intro">
      <h3>{{ currentStepInfo.title || `步骤 ${step}` }}</h3>
      <p class="step-description">{{ currentStepInfo.description || '请考生进行自我介绍' }}</p>
    </div>

    <!-- 步骤 2 -->
    <div v-if="step === 2" class="step-intro">
      <h3>{{ currentStepInfo.title || `步骤 ${step}` }}</h3>
      <p class="step-description">{{ currentStepInfo.description || 'Please introduce yourself' }}</p>
    </div>

    <!-- 步骤 3: 英文翻译 -->
    <div v-if="step === 3" class="step-translation">
      <h3>{{ currentStepInfo.title || `步骤 ${step}` }}</h3>
      <div v-if="examStore.translationQuestion" class="question-display">
        <div class="question-content" v-html="renderQuestion(examStore.translationQuestion)"></div>
        <!-- 添加查看/重新抽取按钮 -->
        <button @click="openQuestionSelection('translation')" class="select-btn" style="margin-top: 10px;">
          查看题目
        </button>
      </div>
      <div v-else class="no-question">
        <button @click="openQuestionSelection('translation')" class="select-btn">
          抽取翻译题目
        </button>
      </div>
    </div>

    <!-- 步骤 4: 专业问题 -->
    <div v-if="step === 4" class="step-professional">
      <h3>{{ currentStepInfo.title || `步骤 ${step}` }}</h3>
      <!-- 已抽取的题目 -->
      <div v-if="examStore.professionalQuestion" class="question-display">
        <div class="question-content" v-html="renderQuestion(examStore.professionalQuestion)"></div>
        <!-- 添加查看/重新抽取按钮 -->
        <button @click="viewDrawnProfessionalQuestion" class="select-btn" style="margin-top: 10px;">
          查看题目
        </button>
      </div>
      <!-- 没有专业题时显示抽取按钮，点击后弹出科目选择弹窗 -->
      <div v-else class="no-question">
        <button @click="openProfessionalQuestion" class="select-btn">
          抽取专业题目
        </button>
      </div>
    </div>

    <!-- 步骤 5: 综合问答 -->
    <div v-if="step === 5" class="step-qna">
      <h3>{{ currentStepInfo.title || `步骤 ${step}` }}</h3>
      <p class="step-description">{{ currentStepInfo.description || '考官可进行综合提问' }}</p>
    </div>

    <!-- 步骤 6: 考试结束 -->
    <div v-if="step === 6" class="step-complete">
      <h3>{{ currentStepInfo.title || `步骤 ${step}` }}</h3>
      <p class="step-description">{{ currentStepInfo.description || '感谢考生的配合！' }}</p>
    </div>

    <!-- 科目选择弹窗 -->
    <div v-if="showSubjectModal" class="modal-overlay subject-modal-overlay">
      <div
        class="modal subject-modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby="subject-modal-title"
        @click.stop
      >
        <div class="subject-modal-header">
          <div class="subject-modal-heading">
            <span class="subject-modal-icon" aria-hidden="true">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                <path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20" />
                <path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2Z" />
                <path d="M9 7h6" />
                <path d="M9 11h4" />
              </svg>
            </span>
            <div>
              <h3 id="subject-modal-title">选择专业科目</h3>
              <p v-if="subjects.length > 0" class="subject-modal-subtitle">
                仅显示题库中已有题目的科目，共 {{ subjects.length }} 个可选
              </p>
              <p v-else class="subject-modal-subtitle">从题库中已有题目的科目里选择抽题范围</p>
            </div>
          </div>
          <button type="button" class="subject-modal-close" aria-label="关闭" @click="closeSubjectModal">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true">
              <path d="M6 6l12 12M18 6L6 18" />
            </svg>
          </button>
        </div>

        <div v-if="subjects.length === 0" class="subject-empty">
          <div class="subject-empty-icon" aria-hidden="true">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
              <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z" />
              <path d="M12 11v5" />
              <path d="M9.5 13.5h5" />
            </svg>
          </div>
          <h4 class="subject-empty-title">暂无可抽取的专业科目</h4>
          <p class="subject-empty-hint">当前题库中还没有设置科目的专业题目，请先补充题目后再抽取。</p>
          <div class="subject-empty-guide">
            <span class="subject-empty-guide-num">1</span>
            <p>打开 <strong>题库管理 → 专业题目</strong>，添加题目并选择对应科目</p>
            <span class="subject-empty-guide-num">2</span>
            <p>回到这里点击 <strong>重新检查</strong>，即可选择科目并抽取题目</p>
          </div>
        </div>

        <div v-else class="subject-grid">
          <button
            v-for="subject in subjects"
            :key="subject.code"
            type="button"
            :aria-pressed="selectedSubject === subject.code"
            :class="['subject-item', { selected: selectedSubject === subject.code }]"
            @click="selectedSubject = subject.code"
            @dblclick="confirmSubject"
          >
            <span class="subject-item-main">
              <span class="subject-item-radio" aria-hidden="true"></span>
              <span class="subject-item-name">{{ subject.name }}</span>
            </span>
            <span class="subject-item-count">{{ subject.questionCount }} 道题</span>
          </button>
        </div>

        <div class="subject-modal-footer">
          <template v-if="subjects.length === 0">
            <button type="button" class="subject-link-btn" @click="goToQuestionEditor">
              前往题库管理
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M7 17 17 7" />
                <path d="M8 7h9v9" />
              </svg>
            </button>
            <div class="subject-footer-actions">
              <button type="button" class="subject-btn-ghost" @click="closeSubjectModal">关闭</button>
              <button type="button" class="subject-btn-primary" :disabled="subjectsLoading" @click="reloadSubjects">
                {{ subjectsLoading ? '检查中...' : '重新检查' }}
              </button>
            </div>
          </template>
          <template v-else>
            <span class="subject-selection-summary">
              {{ selectedSubjectName ? `已选择：${selectedSubjectName}` : '请选择一个科目' }}
            </span>
            <div class="subject-footer-actions">
              <button type="button" class="subject-btn-ghost" @click="closeSubjectModal">取消</button>
              <button type="button" class="subject-btn-primary" :disabled="!selectedSubject" @click="confirmSubject">
                确定
              </button>
            </div>
          </template>
        </div>
      </div>
    </div>

    <!-- 图片预览弹窗 -->
    <div v-if="showImagePreview" class="image-preview-overlay" @click="closeImagePreview">
      <div class="image-preview-content" @click.stop>
        <button class="image-preview-close" @click="closeImagePreview">&times;</button>
        <img :src="previewImageUrl" alt="图片预览" class="image-preview-img">
      </div>
    </div>

    <!-- 题目选择弹窗 -->
    <div v-if="showQuestionModal" class="modal-overlay">
      <div class="modal question-modal" @click.stop>
        <div class="modal-header">
          <h3>{{ modalTitle }}</h3>
          <button class="modal-close" @click="closeModal">&times;</button>
        </div>

        <!-- 加载状态 -->
        <div v-if="loading" class="loading-state">
          <div class="spinner"></div>
          <p>正在加载题目...</p>
        </div>

        <!-- 题目选择区域 -->
        <div class="question-grid-container">
          <div class="question-stats">
            总计: {{ questions.length }} | 已使用: {{ usedCount }} | 可用: {{ availableCount }}
            <span v-if="selectedQuestionId" class="selected-hint">（已抽取）</span>
          </div>

          <!-- 题目网格（始终显示，抽取时禁用交互） -->
          <div class="question-grid" :class="{ drawing: isDrawing }">
            <div
              v-for="(q, index) in questions"
              :key="q.id"
              class="question-item"
              :class="getQuestionClass(q)"
              :data-question-id="q.id"
              :data-index="index"
            >
              <span class="question-number">{{ index + 1 }}</span>
              <span class="question-status">
                {{ selectedQuestionId === q.id ? '已抽取' : (q.is_used ? '已使用' : '可用') }}
              </span>
            </div>
          </div>

          <!-- 抽取动画（叠加在网格上方） -->
          <div v-if="isDrawing" class="drawing-overlay">
            <div class="drawing-spinner"></div>
            <p class="drawing-text">正在抽取题目...</p>
          </div>
          <div class="modal-footer">
            <!-- 抽取/确定按钮 -->
            <button
              v-if="!selectedQuestionId && !isLockedProfessionalView"
              @click="startDraw"
              :disabled="availableCount === 0 || isDrawing"
              class="draw-btn"
            >
              开始抽取
            </button>
            <button
              v-else
              @click="closeModal"
              class="confirm-btn"
            >
              确定
            </button>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup>
import { ref, computed, onMounted, onUnmounted } from 'vue'
import { useExamStore } from '@/stores/exam'
import { useToastStore } from '@/stores/toast'
import api from '@/api'

const props = defineProps({
  step: {
    type: Number,
    required: true
  }
})

const examStore = useExamStore()
const toast = useToastStore()

// 当前步骤信息 - 从 store 动态获取
const currentStepInfo = computed(() => {
  return examStore.stepInfos.find(s => s.step_number === props.step) || {}
})

// 科目列表 - 从数据库加载
const subjects = ref([])
const subjectsLoading = ref(false)

// 加载科目列表
const loadSubjects = async () => {
  subjectsLoading.value = true
  try {
    const response = await api.get('/api/subjects')
    if (response.success && response.data) {
      // 仅保留已有题目的专业科目，避免抽题时出现空科目
      subjects.value = response.data
        .filter(s => Number(s.questionCount || 0) > 0)
        .map(s => ({
          code: s.value,
          name: s.label || s.value,
          questionCount: Number(s.questionCount || 0)
        }))
    }
  } catch (error) {
    console.error('加载科目列表失败:', error)
  } finally {
    subjectsLoading.value = false
  }
}

// 重新检查可抽取科目
const reloadSubjects = async () => {
  await loadSubjects()
  if (subjects.value.length === 0) {
    toast.info('仍未检测到可抽取的专业科目，请先在题库中添加题目并设置科目')
  }
}

// 前往题库管理（新标签页打开，保留当前考试进度）
const goToQuestionEditor = () => {
  window.open('/editor', '_blank', 'noopener')
}

// 组件挂载时加载科目
onMounted(() => {
  loadSubjects()
  window.addEventListener('keydown', handleSubjectModalEscape, true)
  // 注册全局图片预览函数（供v-html中的onclick调用）
  window.showImagePreview = (url) => {
    previewImageUrl.value = url
    showImagePreview.value = true
  }
})

// 组件卸载时清理定时器
onUnmounted(() => {
  if (animationTimer.value) {
    clearInterval(animationTimer.value)
  }
  window.removeEventListener('keydown', handleSubjectModalEscape, true)
})

// Esc 关闭科目选择弹窗（不影响其他快捷键）
function handleSubjectModalEscape(event) {
  if (event.key !== 'Escape' || !showSubjectModal.value) return
  event.preventDefault()
  event.stopImmediatePropagation()
  closeSubjectModal()
}

// 状态
const showQuestionModal = ref(false)
const showSubjectModal = ref(false)  // 科目选择弹窗显示
const showImagePreview = ref(false)  // 图片放大预览
const previewImageUrl = ref('')      // 预览图片URL
const currentQuestionType = ref('')
const questions = ref([])
const selectedSubject = ref('')
const loading = ref(false)
const selectedQuestionId = ref(null)  // 被抽中的题目ID
const isDrawing = ref(false)  // 抽取中状态
const tempHighlightId = ref(null)   // 动画中临时高亮的题目ID
const animationTimer = ref(null)     // 动画定时器引用

// 计算属性
const usedCount = computed(() => questions.value.filter(q => q.is_used).length)
const availableCount = computed(() => questions.value.filter(q => !q.is_used).length)

const modalTitle = computed(() => {
  if (currentQuestionType.value === 'translation') {
    return '翻译题目抽取'
  }
  const subject = subjects.value.find(s => s.code === selectedSubject.value)
  return `专业题目抽取 - ${subject?.name || selectedSubject.value || ''}`
})

const selectedSubjectName = computed(() => {
  return subjects.value.find(s => s.code === selectedSubject.value)?.name || ''
})

// 已抽取专业题目后，锁定原科目，禁止更换科目或重复抽题
const hasDrawnProfessionalQuestion = computed(() => {
  return Boolean(examStore.professionalQuestion || examStore.currentProfessionalQuestionId)
})

const isLockedProfessionalView = computed(() => {
  return currentQuestionType.value === 'professional' && hasDrawnProfessionalQuestion.value
})

// 解析当前考生已抽取专业题目对应的科目
const resolveDrawnProfessionalSubject = async () => {
  if (examStore.currentProfessionalSubject) {
    return examStore.currentProfessionalSubject
  }
  if (examStore.currentProfessionalQuestionId) {
    try {
      const response = await api.get(`/exam-api/questions/professional/id/${examStore.currentProfessionalQuestionId}`)
      if (response.success && response.data?.subject) {
        examStore.currentProfessionalSubject = response.data.subject
        return response.data.subject
      }
    } catch (error) {
      console.error('获取已抽专业题目科目失败:', error)
    }
  }
  if (selectedSubject.value) {
    return selectedSubject.value
  }
  return examStore.currentStudentInfo?.professionalSubject || ''
}

// 查看已抽取的专业题目：锁定原科目，直接进入题目列表，不再弹出科目选择
const viewDrawnProfessionalQuestion = async () => {
  const lockedSubject = await resolveDrawnProfessionalSubject()
  if (!lockedSubject) {
    toast.warning('无法确定当前考生的专业科目，请刷新页面后重试')
    return
  }
  selectedSubject.value = lockedSubject
  await openQuestionSelection('professional')
}

// 科目选择
// 关闭科目选择弹窗
const closeSubjectModal = () => {
  showSubjectModal.value = false
  selectedSubject.value = ''
}

// 确认科目选择
const confirmSubject = async () => {
  if (!selectedSubject.value) return
  if (hasDrawnProfessionalQuestion.value) {
    showSubjectModal.value = false
    await viewDrawnProfessionalQuestion()
    return
  }
  showSubjectModal.value = false
  openQuestionSelection('professional')
}

// 打开专业题抽题 - 触发科目选择弹窗
const openProfessionalQuestion = async () => {
  if (hasDrawnProfessionalQuestion.value) {
    await viewDrawnProfessionalQuestion()
    return
  }
  selectedSubject.value = ''
  await loadSubjects()
  showSubjectModal.value = true
}

// 科目选择（保留原逻辑用于兼容）
const selectSubject = (code) => {
  selectedSubject.value = code
  openQuestionSelection('professional')
}

// 打开题目选择弹窗
const openQuestionSelection = async (type) => {
  currentQuestionType.value = type
  showQuestionModal.value = true
  loading.value = true
  isDrawing.value = false  // 重置抽取状态
  selectedQuestionId.value = null

  try {
    let url = `/exam-api/questions/${type}`
    if (type === 'professional' && selectedSubject.value) {
      url += `?subject=${selectedSubject.value}`
    }

    const response = await api.get(url)
    if (response.success && response.data) {
      questions.value = response.data

      // 根据题目类型使用对应的已使用ID列表，避免ID冲突
      const usedIds = type === 'translation'
        ? (examStore.usedTranslationQuestionIds || [])
        : (examStore.usedProfessionalQuestionIds || [])
      console.log('[DEBUG] Marking used questions for', type, ', usedIds:', usedIds)
      questions.value.forEach(q => {
        if (usedIds.includes(q.id)) {
          q.is_used = true
        }
      })

      console.log('获取题目数据:', questions.value.slice(0, 3))

      // 检查当前考生是否已经抽取过题目
      if (type === 'professional' && examStore.currentProfessionalQuestionId) {
        // 找到对应的题目ID并设置选中状态
        const alreadySelected = questions.value.find(q => q.id === examStore.currentProfessionalQuestionId)
        if (alreadySelected) {
          selectedQuestionId.value = alreadySelected.id
        }
      } else if (type === 'translation' && examStore.currentTranslationQuestionId) {
        const alreadySelected = questions.value.find(q => q.id === examStore.currentTranslationQuestionId)
        if (alreadySelected) {
          selectedQuestionId.value = alreadySelected.id
        }
      }
    } else {
      toast.error('获取题目失败')
    }
  } catch (error) {
    toast.error('获取题目失败: ' + error.message)
  } finally {
    loading.value = false
  }
}

// 关闭弹窗
// 关闭弹窗
const closeModal = () => {
  // 清理动画定时器
  if (animationTimer.value) {
    clearInterval(animationTimer.value)
    animationTimer.value = null
  }

  showQuestionModal.value = false
  selectedQuestionId.value = null
  isDrawing.value = false
  tempHighlightId.value = null
}

// 图片预览
const openImagePreview = (url) => {
  previewImageUrl.value = url
  showImagePreview.value = true
}

const closeImagePreview = () => {
  showImagePreview.value = false
  previewImageUrl.value = ''
}

// 开始抽取 - 转圈动画版（参考旧版 + 速度递增 + 弹跳效果）
const startDraw = async () => {
  if (currentQuestionType.value === 'professional' && hasDrawnProfessionalQuestion.value) {
    toast.warning('专业题目已抽取，不能重复抽取或更换科目')
    closeModal()
    return
  }

  const availableQuestions = questions.value.filter(q => !q.is_used)
  if (availableQuestions.length === 0) {
    toast.warning('没有可用的题目')
    return
  }

  if (isDrawing.value) return  // 防止重复点击

  // 1. 立即发起API请求
  isDrawing.value = true

  // 只对可用题目进行动画扫描
  const questionList = availableQuestions

  let url = `/exam-api/questions/${currentQuestionType.value}/random?exclude_used=true`
  if (currentQuestionType.value === 'professional' && selectedSubject.value) {
    url += `&subject=${selectedSubject.value}`
  }

  try {
    const response = await api.get(url)

    if (!response.success || !response.data) {
      throw new Error('没有可用的题目')
    }

    const selectedQuestion = response.data

    // 找到目标题目在可用题目列表中的索引
    const targetQuestionIndex = questionList.findIndex(q => q.id === selectedQuestion.id)

    // 2. 开始转圈动画（3圈，速度递增）
    await runSelectionAnimation(questionList, targetQuestionIndex)

    // 3. 动画结束后，触发弹跳效果
    tempHighlightId.value = selectedQuestion.id

    // 等待弹跳效果
    await new Promise(resolve => setTimeout(resolve, 500))

    // 4. 变成"已抽取"状态
    tempHighlightId.value = null
    selectedQuestionId.value = selectedQuestion.id

    // 更新题目状态
    if (targetQuestionIndex !== -1) {
      questionList[targetQuestionIndex].is_used = true
    }

    // 更新 usedQuestionIds 到 store
    if (!examStore.usedQuestionIds.includes(selectedQuestion.id)) {
      examStore.usedQuestionIds = [...examStore.usedQuestionIds, selectedQuestion.id]
    }

    // 计算题目编号
    const questionNumber = targetQuestionIndex + 1

    // 保存题目到store
    const questionContent = selectedQuestion.content || selectedQuestion.question_data
    if (currentQuestionType.value === 'translation') {
      examStore.translationQuestion = questionContent
      examStore.currentTranslationQuestionId = selectedQuestion.id
    } else {
      examStore.professionalQuestion = questionContent
      examStore.currentProfessionalQuestionId = selectedQuestion.id
      examStore.currentProfessionalSubject = selectedSubject.value
    }

    // 保存题目ID到后端
    if (examStore.currentStudent) {
      try {
        const updateData = {}
        if (currentQuestionType.value === 'translation') {
          updateData.translationQuestionId = selectedQuestion.id
          updateData.translationQuestion = typeof selectedQuestion.content === 'string'
            ? selectedQuestion.content
            : JSON.stringify(selectedQuestion.content || selectedQuestion.question_data)
        } else {
          updateData.professionalQuestionId = selectedQuestion.id
          updateData.professionalQuestion = typeof selectedQuestion.content === 'string'
            ? selectedQuestion.content
            : JSON.stringify(selectedQuestion.content || selectedQuestion.question_data)
          updateData.professionalSubject = selectedSubject.value
        }
        await api.put(`/exam-api/students/${examStore.currentStudent}`, updateData)
        await examStore.saveProgress()
      } catch (error) {
        console.error('保存题目ID失败:', error)
      }
    }

    toast.success(`题目抽取成功 - 第 ${questionNumber} 题`)
    isDrawing.value = false

  } catch (error) {
    if (animationTimer.value) {
      clearInterval(animationTimer.value)
      animationTimer.value = null
    }
    tempHighlightId.value = null
    isDrawing.value = false
    toast.error('抽取失败: ' + error.message)
  }
}

// 转圈动画函数 - 3圈，速度递增
const runSelectionAnimation = (questionList, targetIndex) => {
  return new Promise((resolve) => {
    const maxRounds = 3
    const totalQuestions = questionList.length

    // 速度递增：100ms -> 80ms -> 60ms
    const speeds = [100, 80, 60]

    let currentRound = 0
    let currentIndex = 0
    let animationCount = 0
    const totalAnimations = maxRounds * totalQuestions + targetIndex

    // 使用递进速度
    const runRound = (roundIndex) => {
      if (roundIndex >= maxRounds) {
        // 动画完成，停在目标位置
        tempHighlightId.value = questionList[targetIndex].id
        resolve()
        return
      }

      const interval = speeds[Math.min(roundIndex, speeds.length - 1)]

      const roundTimer = setInterval(() => {
        // 移除之前的高亮
        tempHighlightId.value = null

        // 高亮当前项
        tempHighlightId.value = questionList[currentIndex].id

        animationCount++
        currentIndex = (currentIndex + 1) % totalQuestions

        // 检查是否完成当前圈
        if (currentIndex === 0) {
          currentRound++
          clearInterval(roundTimer)

          // 如果达到目标位置，提前结束
          if (animationCount >= totalAnimations) {
            tempHighlightId.value = questionList[targetIndex].id
            resolve()
          } else {
            // 继续下一圈
            runRound(roundIndex + 1)
          }
        }

        // 如果已经达到目标位置
        if (animationCount >= totalAnimations) {
          clearInterval(roundTimer)
          tempHighlightId.value = questionList[targetIndex].id
          resolve()
        }
      }, interval)
    }

    // 开始第一圈
    runRound(0)
  })
}

// 获取题目样式类
const getQuestionClass = (question) => {
  const classes = []

  // 1. 选中的题目 - 橙色高亮 + 弹跳
  if (selectedQuestionId.value === question.id) {
    classes.push('selected')
  }
  // 2. 已使用题目 - 灰色（优先级高于扫描中）
  else if (question.is_used) {
    classes.push('used')
  }
  // 3. 扫描中高亮 - 黄色脉冲（只对可用题目生效）
  else if (tempHighlightId.value === question.id && isDrawing.value) {
    classes.push('animating')
  }
  // 4. 可用题目 - 绿色
  else {
    classes.push('available')
  }

  return classes.join(' ')
}

// 渲染题目内容
const escapeHtml = (text) => {
  if (!text) return ''
  const div = document.createElement('div')
  div.textContent = text
  return div.innerHTML
}

const normalizeImageData = (item) => {
  if (!Array.isArray(item) || item[0] !== 'img' || typeof item[1] !== 'object' || !item[1]) {
    return null
  }
  const src = item[1].src
  const thumb = item[1].thumb
  if (!src || !thumb) return null
  return { src, thumb }
}

// 判断是否为套题格式
const isQuestionSet = (data) => {
  if (!data || !Array.isArray(data)) return false
  return data.length > 0 && typeof data[0] === 'object' && 'content' in data[0]
}

// 渲染单个题目内容（支持图片）
const renderContentItems = (contentArray) => {
  if (!contentArray || !Array.isArray(contentArray)) return ''
  return contentArray.map(item => {
    if (Array.isArray(item) && item[0] === 'txt') {
      return `<p>${escapeHtml(item[1] || '')}</p>`
    }
    const imageData = normalizeImageData(item)
    if (imageData) {
      return `<div class="image-container" onclick="showImagePreview('${imageData.src}')" title="点击查看原图"><img src="${imageData.thumb}" alt="题目图片缩略图"></div>`
    }
    return ''
  }).join('')
}

const renderQuestion = (questionData) => {
  if (!questionData) return ''

  try {
    // 处理各种可能的数据格式
    let data = questionData

    // 如果是字符串，尝试解析为 JSON
    if (typeof data === 'string') {
      try {
        data = JSON.parse(data)
      } catch {
        // 如果解析失败，直接返回字符串
        return escapeHtml(data)
      }
    }

    // 如果是数组，先判断是否是套题格式
    if (Array.isArray(data)) {
      // 检查是否是套题格式（每个元素是包含content字段的对象）
      if (isQuestionSet(data)) {
        // 套题：渲染所有子题
        return data.map((sub, index) => {
          return `<div class="sub-question">
            <div class="sub-question-label">第 ${index + 1} 题</div>
            <div class="sub-question-content">${renderContentItems(sub.content)}</div>
          </div>`
        }).join('')
      }

      // 普通数组：原有逻辑
      return data.map(item => {
        if (Array.isArray(item) && item[0] === 'txt') {
          return `<p>${escapeHtml(item[1])}</p>`
        }
        const imageData = normalizeImageData(item)
        if (imageData) {
          return `<div class="image-container" onclick="showImagePreview('${imageData.src}')" title="点击查看原图"><img src="${imageData.thumb}" alt="题目图片缩略图"></div>`
        }
        return ''
      }).join('')
    }

    // 如果是对象，尝试获取 content 字段
    if (typeof data === 'object' && data !== null && data.content) {
      return renderQuestion(data.content)
    }
  } catch (e) {
    console.error('渲染题目失败:', e)
    return escapeHtml(String(questionData))
  }

  return escapeHtml(String(questionData))
}

defineExpose({ startDraw })
</script>

<style scoped>
.step-content-wrapper {
  padding: 20px;
  background: #fff;
  border-radius: 12px;
  min-height: 300px;
}

.step-intro,
.step-qna,
.step-complete {
  text-align: center;
  padding: 40px;
}

.step-intro h3,
.step-qna h3,
.step-complete h3 {
  font-size: 1.5rem;
  margin-bottom: 15px;
}

.step-description {
  white-space: pre-line;
  line-height: 1.6;
}

.question-display {
  padding: 20px;
  background: #f8f9fa;
  border-radius: 8px;
}

.question-content {
  line-height: 1.8;
}

.no-question {
  text-align: center;
  padding: 40px;
}

.select-btn {
  padding: 12px 30px;
  background: #007bff;
  color: white;
  border: none;
  border-radius: 8px;
  font-size: 16px;
  cursor: pointer;
  transition: all 0.2s;
}

.select-btn:hover {
  background: #0056b3;
  transform: scale(1.02);
}

/* 科目选择 */
.subject-selection {
  text-align: center;
}

.subject-selection p {
  margin-bottom: 20px;
  color: #666;
}

.subject-buttons {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 10px;
}

.subject-btn {
  padding: 10px 20px;
  background: #fff;
  border: 2px solid #007bff;
  border-radius: 8px;
  color: #007bff;
  font-size: 14px;
  cursor: pointer;
  transition: all 0.2s;
}

.subject-btn:hover {
  background: #007bff;
  color: white;
}

/* 弹窗样式 */
.modal-overlay {
  position: fixed;
  top: 0;
  left: 0;
  width: 100%;
  height: 100%;
  background: rgba(0, 0, 0, 0.5);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 1000;
}

.question-modal {
  background: white;
  border-radius: 12px;
  width: 90%;
  max-width: 800px;
  max-height: 80vh;
  overflow: hidden;
  display: flex;
  flex-direction: column;
}

.modal-header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 15px 20px;
  border-bottom: 1px solid #dee2e6;
}

.modal-header h3 {
  margin: 0;
}

.modal-close {
  background: none;
  border: none;
  font-size: 28px;
  cursor: pointer;
  color: #999;
  line-height: 1;
}

.loading-state {
  text-align: center;
  padding: 60px;
}

.spinner {
  width: 40px;
  height: 40px;
  border: 4px solid #f3f3f3;
  border-top: 4px solid #007bff;
  border-radius: 50%;
  animation: spin 1s linear infinite;
  margin: 0 auto 20px;
}

@keyframes spin {
  0% { transform: rotate(0deg); }
  100% { transform: rotate(360deg); }
}

.question-grid-container {
  flex: 1;
  padding: 20px;
  overflow-y: auto;
  position: relative;
}

.question-stats {
  text-align: center;
  padding: 10px;
  color: #666;
  font-size: 14px;
  margin-bottom: 15px;
}

.question-stats .selected-hint {
  color: #28a745;
  font-weight: bold;
  margin-left: 10px;
}

/* 抽取动画 - 叠加在网格上方 */
.drawing-overlay {
  position: absolute;
  top: 50%;
  left: 50%;
  transform: translate(-50%, -50%);
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  padding: 30px 50px;
  background: rgba(255, 255, 255, 0.95);
  border-radius: 12px;
  box-shadow: 0 4px 20px rgba(0, 0, 0, 0.15);
  z-index: 10;
}

.drawing-spinner {
  width: 50px;
  height: 50px;
  border: 5px solid #e9ecef;
  border-top: 5px solid #007bff;
  border-radius: 50%;
  animation: spin 0.8s linear infinite;
}

.drawing-text {
  margin-top: 15px;
  color: #007bff;
  font-size: 16px;
  font-weight: 500;
}

.question-grid {
  transition: opacity 0.2s;
}

.question-grid.drawing {
  opacity: 0.5;
  pointer-events: none;
}

.question-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(80px, 1fr));
  gap: 10px;
}

.question-item {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  padding: 15px 10px;
  border-radius: 8px;
  transition: all 0.2s;
  color: white;
}

/* 未抽题目 - 绿色 */
.question-item.available {
  background: #28a745 !important;
  color: white !important;
  cursor: pointer;
}

/* 已抽过题目 - 灰色 */
.question-item.used {
  background: #6c757d !important;
  color: white !important;
  opacity: 0.5;
}

/* 当前选中题目 - 高亮橙红色 */
.question-item.selected {
  background: #fd7e14 !important;
  color: white !important;
  opacity: 1 !important;
  transform: scale(1.1);
  box-shadow: 0 4px 12px rgba(253, 126, 20, 0.6);
  border: 2px solid #fff;
  animation: bounce 0.5s ease-out;
}

/* 扫描中高亮 - 脉冲动画 */
.question-item.animating {
  background: #fff3cd !important;
  color: #856404 !important;
  border: 2px solid #ffc107 !important;
  transform: scale(1.1);
  box-shadow: 0 6px 16px rgba(255, 193, 7, 0.4);
  animation: pulse 0.15s ease-in-out;
}

/* 脉冲动画 */
@keyframes pulse {
  0% { transform: scale(1); }
  50% { transform: scale(1.15); }
  100% { transform: scale(1.1); }
}

/* 弹跳动画 */
@keyframes bounce {
  0% { transform: scale(1.1); }
  25% { transform: scale(1.25); }
  50% { transform: scale(1.05); }
  75% { transform: scale(1.15); }
  100% { transform: scale(1.1); }
}

.question-item.selected .question-status {
  color: white !important;
}

.question-item .question-status {
  color: inherit;
  opacity: 0.9;
}

.question-number {
  font-size: 18px;
  font-weight: bold;
  color: inherit;
}

.question-status {
  font-size: 12px;
  margin-top: 5px;
}

.modal-footer {
  padding: 15px 20px;
  border-top: 1px solid #dee2e6;
  text-align: center;
}

.draw-btn {
  padding: 12px 40px;
  background: #28a745;
  color: white;
  border: none;
  border-radius: 8px;
  font-size: 16px;
  cursor: pointer;
  transition: all 0.2s;
}

.draw-btn:hover:not(:disabled) {
  background: #218838;
}

.draw-btn:disabled {
  background: #ccc;
  cursor: not-allowed;
}

/* 抽取完成后的操作区域 */
.completed-actions {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 20px;
}

.completed-text {
  color: #28a745;
  font-size: 16px;
  font-weight: bold;
}

.confirm-btn {
  padding: 12px 40px;
  background: #007bff;
  color: white;
  border: none;
  border-radius: 8px;
  font-size: 16px;
  cursor: pointer;
  transition: all 0.2s;
}

.confirm-btn:hover {
  background: #0056b3;
}

.drawing-state {
  flex: 1;
  padding: 20px;
  display: flex;
  flex-direction: column;
}

.drawing-text {
  text-align: center;
  font-size: 18px;
  color: #007bff;
  margin-bottom: 20px;
}

.question-item {
  min-height: 60px;
}

/* 图片容器 - 点击放大 */
.image-container {
  display: inline-block;
  width: 180px;
  height: 120px;
  margin: 4px;
  cursor: pointer;
  overflow: hidden;
  border-radius: 4px;
  box-shadow: 0 2px 6px rgba(0, 0, 0, 0.15);
  transition: transform 0.2s, box-shadow 0.2s;
}

.image-container:hover {
  transform: scale(1.05);
  box-shadow: 0 4px 10px rgba(0, 0, 0, 0.25);
}

.image-container img {
  width: 100%;
  height: 100%;
  object-fit: contain;
  background: #fff;
}

/* 图片预览弹窗 */
.image-preview-overlay {
  position: fixed;
  top: 0;
  left: 0;
  right: 0;
  bottom: 0;
  background: rgba(0, 0, 0, 0.9);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 10000;
  padding: 40px;
  box-sizing: border-box;
}

.image-preview-content {
  position: relative;
  max-width: 100%;
  max-height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
}

.image-preview-img {
  max-width: 100%;
  max-height: calc(100vh - 80px);
  object-fit: contain;
  border-radius: 8px;
  box-shadow: 0 4px 20px rgba(0, 0, 0, 0.5);
}

.image-preview-close {
  position: absolute;
  top: -40px;
  right: 0;
  background: rgba(255, 255, 255, 0.2);
  border: none;
  color: white;
  font-size: 28px;
  width: 36px;
  height: 36px;
  border-radius: 50%;
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: background 0.2s;
}

.image-preview-close:hover {
  background: rgba(255, 255, 255, 0.4);
}

/* 科目选择弹窗 */
.subject-modal-overlay {
  padding: 20px;
  box-sizing: border-box;
  background: rgba(15, 23, 42, 0.56);
  backdrop-filter: blur(5px);
}

.subject-modal {
  width: min(560px, 100%);
  max-width: 560px;
  max-height: min(680px, calc(100vh - 40px));
  background: #fff;
  border: 1px solid rgba(226, 232, 240, 0.95);
  border-radius: 18px;
  box-shadow: 0 24px 64px rgba(15, 23, 42, 0.28), 0 2px 8px rgba(15, 23, 42, 0.08);
  overflow: hidden;
  display: flex;
  flex-direction: column;
  animation: subject-modal-in 0.18s ease-out;
}

@keyframes subject-modal-in {
  from { opacity: 0; transform: translateY(10px) scale(0.98); }
  to { opacity: 1; transform: translateY(0) scale(1); }
}

.subject-modal-header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
  padding: 22px 24px 18px;
  border-bottom: 1px solid #eef2f7;
}

.subject-modal-heading {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
}

.subject-modal-icon {
  width: 40px;
  height: 40px;
  border-radius: 11px;
  background: #eff6ff;
  color: #2563eb;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
}

.subject-modal-icon svg {
  width: 22px;
  height: 22px;
}

.subject-modal-header h3 {
  margin: 0;
  font-size: 18px;
  font-weight: 700;
  color: #0f172a;
  line-height: 1.3;
}

.subject-modal-subtitle {
  margin: 4px 0 0;
  font-size: 12.5px;
  color: #64748b;
  line-height: 1.45;
}

.subject-modal-close {
  width: 32px;
  height: 32px;
  border: none;
  border-radius: 9px;
  background: transparent;
  color: #94a3b8;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  flex-shrink: 0;
  transition: background 0.18s, color 0.18s;
}

.subject-modal-close svg {
  width: 18px;
  height: 18px;
}

.subject-modal-close:hover {
  background: #f1f5f9;
  color: #475569;
}

.subject-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
  padding: 20px 24px;
  overflow-y: auto;
}

.subject-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 15px 16px;
  background: #fff;
  border: 1.5px solid #e2e8f0;
  border-radius: 12px;
  font-family: inherit;
  font-size: 15px;
  font-weight: 600;
  color: #1e293b;
  text-align: left;
  cursor: pointer;
  transition: border-color 0.18s, background 0.18s, box-shadow 0.18s;
}

.subject-item:hover {
  border-color: #93c5fd;
  background: #f8faff;
  box-shadow: 0 4px 12px rgba(37, 99, 235, 0.08);
}

.subject-item:focus-visible {
  outline: 2px solid #2563eb;
  outline-offset: 2px;
}

.subject-item.selected {
  border-color: #2563eb;
  background: #eff6ff;
  color: #1d4ed8;
  box-shadow: 0 0 0 3px rgba(37, 99, 235, 0.12);
}

.subject-item-main {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}

.subject-item-radio {
  position: relative;
  width: 18px;
  height: 18px;
  border: 2px solid #cbd5e1;
  border-radius: 50%;
  background: #fff;
  flex-shrink: 0;
  transition: border-color 0.18s, background 0.18s;
}

.subject-item-radio::after {
  content: '';
  position: absolute;
  inset: 4px;
  border-radius: 50%;
  background: #fff;
  transform: scale(0);
  transition: transform 0.15s;
}

.subject-item.selected .subject-item-radio {
  border-color: #2563eb;
  background: #2563eb;
}

.subject-item.selected .subject-item-radio::after {
  transform: scale(1);
}

.subject-item-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.subject-item-count {
  flex-shrink: 0;
  padding: 4px 8px;
  border-radius: 999px;
  background: #f1f5f9;
  color: #475569;
  font-size: 12px;
  font-weight: 600;
  line-height: 1.2;
}

.subject-item.selected .subject-item-count {
  background: #dbeafe;
  color: #1d4ed8;
}

.subject-empty {
  padding: 28px 24px 24px;
  text-align: center;
  overflow-y: auto;
}

.subject-empty-icon {
  width: 64px;
  height: 64px;
  margin: 0 auto 16px;
  border-radius: 20px;
  border: 1px solid #dbeafe;
  background: linear-gradient(135deg, #eff6ff, #f8fafc);
  color: #3b82f6;
  display: flex;
  align-items: center;
  justify-content: center;
}

.subject-empty-icon svg {
  width: 30px;
  height: 30px;
}

.subject-empty-title {
  margin: 0 0 8px;
  font-size: 17px;
  font-weight: 700;
  color: #1e293b;
}

.subject-empty-hint {
  margin: 0 auto;
  max-width: 380px;
  font-size: 13px;
  line-height: 1.7;
  color: #64748b;
}

.subject-empty-guide {
  max-width: 400px;
  margin: 20px auto 0;
  padding: 14px 16px;
  display: grid;
  grid-template-columns: 22px minmax(0, 1fr);
  gap: 10px;
  align-items: start;
  text-align: left;
  border: 1px solid #e2e8f0;
  border-radius: 12px;
  background: #f8fafc;
}

.subject-empty-guide-num {
  width: 20px;
  height: 20px;
  border-radius: 50%;
  background: #dbeafe;
  color: #1d4ed8;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-size: 11px;
  font-weight: 700;
  line-height: 1;
}

.subject-empty-guide p {
  margin: 0;
  font-size: 12.5px;
  line-height: 1.55;
  color: #475569;
}

.subject-empty-guide strong {
  color: #1e293b;
  font-weight: 600;
}

.subject-modal-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  padding: 16px 24px;
  border-top: 1px solid #eef2f7;
  background: #fbfdff;
}

.subject-selection-summary {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12.5px;
  color: #64748b;
}

.subject-footer-actions {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-shrink: 0;
  margin-left: auto;
}

.subject-btn-ghost,
.subject-btn-primary {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 9px 18px;
  border-radius: 9px;
  font-family: inherit;
  font-size: 13.5px;
  font-weight: 600;
  cursor: pointer;
  transition: background 0.18s, border-color 0.18s, color 0.18s, box-shadow 0.18s;
}

.subject-btn-ghost {
  border: 1px solid #cbd5e1;
  background: #fff;
  color: #475569;
}

.subject-btn-ghost:hover {
  border-color: #94a3b8;
  background: #f8fafc;
  color: #1e293b;
}

.subject-btn-primary {
  border: 1px solid #2563eb;
  background: #2563eb;
  color: #fff;
  box-shadow: 0 4px 10px rgba(37, 99, 235, 0.22);
}

.subject-btn-primary:hover:not(:disabled) {
  border-color: #1d4ed8;
  background: #1d4ed8;
}

.subject-btn-primary:disabled {
  border-color: #cbd5e1;
  background: #cbd5e1;
  color: #fff;
  box-shadow: none;
  cursor: not-allowed;
}

.subject-link-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 6px 0;
  border: none;
  background: transparent;
  color: #2563eb;
  font-family: inherit;
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
}

.subject-link-btn svg {
  width: 14px;
  height: 14px;
}

.subject-link-btn:hover {
  color: #1d4ed8;
  text-decoration: underline;
}

@media (max-width: 560px) {
  .subject-modal-overlay {
    padding: 14px;
  }

  .subject-modal-header,
  .subject-modal-footer {
    padding-left: 18px;
    padding-right: 18px;
  }

  .subject-grid {
    grid-template-columns: 1fr;
    padding: 16px 18px;
  }

  .subject-empty {
    padding: 24px 18px 20px;
  }

  .subject-modal-footer {
    flex-wrap: wrap;
  }

  .subject-link-btn {
    width: 100%;
  }

  .subject-footer-actions {
    width: 100%;
    justify-content: flex-end;
  }
}
/* 子题目样式 */
.sub-question {
  margin-bottom: 20px;
  padding: 15px;
  background: #fff;
  border-radius: 8px;
  border-left: 4px solid #007bff;
}

.sub-question:last-child {
  margin-bottom: 0;
}

.sub-question-label {
  font-weight: bold;
  color: #007bff;
  margin-bottom: 10px;
  font-size: 16px;
}

.sub-question-content {
  line-height: 1.8;
}

/* 题目内容中的图片 */
.question-content > img {
  max-width: 30%;
  max-height: 15vh;
  height: auto;
  border-radius: 8px;
  margin: 8px 4px;
  box-shadow: 0 2px 8px rgba(0, 0, 0, 0.1);
  object-fit: contain;
}

/* 内容项中的图片 */
.content-item {
  margin: 8px 0;
}

.content-item img {
  max-width: 30%;
  max-height: 15vh;
  height: auto;
  border-radius: 6px;
  object-fit: contain;
  display: block;
}
</style>
